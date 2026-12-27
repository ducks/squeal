"""Replay a pinned, read-only Discourse boot connection."""
import argparse
from collections import Counter, defaultdict
from contextlib import closing
import hashlib
import json
import os
import re
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

from storage import ROOT, PSQL, Server
from wire_server import packet, until_ready

sys.path.insert(0, str(ROOT / 'scripts/discourse_capture'))
from summarize import messages, row_fields
from snapshot import IDENT, identifier, inventory

CAPTURE = ROOT / 'evidence/runs/20261202-discourse-capture/squeal_capture'
TRACE = 'e693d62a52c41b474fc4e290733512c0a9a3e5f22e34142b30fc3174ffd156f2'
DUMP = 'caae1fef020e9c2f9feb31870b9e0d6e834ad9f5b1fff9a0f345d742223fe688'


def data_row(payload):
    # libpq prints text unquoted inside the single-quote delimiters. Use byte
    # lengths to find the end even for strings containing quotes and newlines.
    count, _, rest = payload.encode().partition(b' ')
    data = bytearray(struct.pack('!H', int(count)))
    for _ in range(int(count)):
        size, _, rest = rest.partition(b' ')
        n = int(size)
        data.extend(struct.pack('!i', n))
        if n == -1:
            continue
        if n < 0 or rest[:1] != b"'" or rest[n+1:n+2] != b"'":
            raise ValueError('unsupported trace row encoding')
        data.extend(rest[1:n+1])
        rest = rest[n+2:].lstrip(b' ')
    if rest:
        raise ValueError('trailing row data')
    return bytes(data)


def connection():
    raw = (CAPTURE / 'trace/pg-3222-8008.trace').read_bytes()
    if hashlib.sha256(raw).hexdigest() != TRACE:
        raise ValueError('boot trace digest mismatch')
    active = None
    for direction, kind, payload, line in messages(raw.decode()):
        if direction == 'F' and kind == 'Query':
            if active or not payload.startswith('"') or not payload.endswith('"'):
                raise ValueError('unexpected query framing')
            active = (line, payload[1:-1], [], [])
            columns = []
        elif active and direction == 'B':
            if kind == 'RowDescription':
                columns = [field['name'] for field in row_fields(payload)]
            elif kind == 'DataRow':
                active[2].append(data_row(payload))
            elif kind == 'CommandComplete':
                active[3].append(payload.strip('"'))
            elif kind == 'ReadyForQuery':
                yield (*active, columns)
                active = None
            elif kind != 'ParameterStatus':
                raise ValueError(f'unexpected response {kind}')


def type_inventory(rows):
    # pg_type names can repeat across namespaces. Preserve multiplicity and all
    # remaining field lengths, NULLs and bytes, including other OID columns.
    by_name = defaultdict(Counter)
    for body in rows:
        count, size = struct.unpack_from('!Hi', body)
        if count < 2 or size < 1:
            raise ValueError('missing type identity')
        oid = body[6:6 + size]
        name_size, = struct.unpack_from('!i', body, 6 + size)
        start = 10 + size
        if name_size < 1 or start + name_size > len(body):
            raise ValueError('invalid type name')
        name = body[start:start + name_size].decode()
        # FirstNormalObjectId is the boundary between fixed and local OIDs.
        identity = None if int(oid) >= 16384 else oid
        by_name[name][count, identity, body[start + name_size:]] += 1
    return by_name


def type_differences(expected, rows):
    reference = type_inventory(expected)
    actual = type_inventory(rows)
    shared = reference.keys() & actual.keys()
    missing = reference.keys() - actual.keys()
    return dict(
        reference_rows=len(expected),
        actual_rows=len(rows),
        matching_rows=sum((reference[n] & actual[n]).total() for n in shared),
        shared_names=len(shared),
        mismatched_names=sorted(n for n in shared if reference[n] != actual[n]),
        unexpected_names=sorted(actual.keys() - reference.keys()),
        missing_count=len(missing),
        missing_sample=sorted(missing)[:20],
    )


def probe(server):
    results = []
    with closing(server.client()) as client:
        for line, sql, expected, commands, columns in connection():
            client.sendall(packet(b'Q', sql.encode() + b'\0'))
            events = until_ready(client)
            rows = [body for tag, body in events if tag == b'D']
            tags = [body[:-1].decode() for tag, body in events if tag == b'C']
            errors = [dict((f[:1].decode(), f[1:].decode()) for f in body.split(b'\0') if f)
                      for tag, body in events if tag == b'E']
            results.append(dict(line=line, commands=tags, reference=commands,
                                rows_match=rows == expected, tags_match=tags == commands,
                                sqlstate=errors[0]['C'] if errors else None))
            if not results[-1]['rows_match'] and columns[:2] == ['oid', 'typname']:
                results[-1]['type_differences'] = type_differences(expected, rows)
            if errors:
                break
    return results


def live_elements(server):
    # Follow the adapter's dependencies on a separate connection. The pinned
    # element query embeds the source server's database-specific identities.
    discovery = {line: (sql, rows) for line, sql, rows, _, _ in connection()
                 if line in (55, 102, 124)}
    with closing(server.client()) as client:
        def execute(sql):
            client.sendall(packet(b'Q', sql.encode() + b'\0'))
            events = until_ready(client)
            if any(tag == b'E' for tag, _ in events):
                raise AssertionError(f'live discovery failed for {sql}')
            return [body for tag, body in events if tag == b'D']

        ids = []
        for line in (55, 102):
            for body in execute(discovery[line][0]):
                size, = struct.unpack_from('!i', body, 2)
                ids.append(int(body[6:6 + size]))
        sql, reference = discovery[124]
        prefix, separator, _ = sql.partition('t.typelem IN (')
        if not separator or not ids:
            raise ValueError('missing element discovery inputs')
        rows = execute(prefix + separator + ','.join(map(str, ids)) + ')')
        expected = Counter({name: counts.total() for name, counts in type_inventory(reference).items()})
        actual = Counter({name: counts.total() for name, counts in type_inventory(rows).items()})
        return dict(input_ids=len(ids), actual_rows=len(rows), reference_rows=len(reference),
                    missing_names=sorted((expected - actual).elements()),
                    unexpected_names=sorted((actual - expected).elements()))


def verify_counts(server, tables):
    with closing(server.client()) as client:
        for table in tables:
            name = '.'.join('"' + table[k].replace('"', '""') + '"' for k in ('schema', 'table'))
            client.sendall(packet(b'Q', f'SELECT 1 FROM {name}'.encode() + b'\0'))
            events = until_ready(client)
            if any(tag == b'E' for tag, _ in events) or sum(tag == b'D' for tag, _ in events) != table['rows']:
                raise AssertionError(f'row count mismatch in {name}')


def adapter_schema(dump, tables):
    schema = {t['table']: dict(columns=t['columns'], primary=[]) for t in tables}
    # The digest pins the dump and its two-line ALTER TABLE syntax.
    pattern = re.compile(
        rf'^ALTER TABLE ONLY public\.({IDENT})\n    ADD CONSTRAINT {IDENT} PRIMARY KEY '
        rf'\(({IDENT}(?:, {IDENT})*)\);$', re.MULTILINE)
    for match in pattern.finditer(dump.read_text()):
        table = schema[identifier(match[1])]
        if table['primary']:
            raise ValueError('duplicate primary key')
        table['primary'] = [identifier(m[0]) for m in re.finditer(IDENT, match[2])]
    if sum(bool(t['primary']) for t in schema.values()) != 379:
        raise ValueError('primary key inventory mismatch')
    return schema


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/squeal')
    parser.add_argument('--active-record', action='store_true', help='Also exercise the Ruby PostgreSQL adapter')
    args = parser.parse_args()
    dump = CAPTURE / 'fixture.sql'
    data = inventory(dump)
    if data['dump_sha256'] != DUMP:
        raise ValueError('fixture digest mismatch')
    binary = args.binary.resolve()
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        server = Server(base / 'store', base, binary=binary)
        try:
            subprocess.run([PSQL, '-X', '-w', '-At', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1',
                            '-p', str(server.port), '-U', 'tester', '-d', 'postgres', '-f', dump],
                           check=True, stdout=subprocess.DEVNULL,
                           env={k: v for k, v in os.environ.items() if not k.startswith('PG')})
        finally:
            server.kill()
        server = Server(base / 'store', base, binary=binary)
        try:
            verify_counts(server, data['tables'])
            results = probe(server)
            elements = live_elements(server) if len(results) == 25 and not any(r["sqlstate"] for r in results) else None
            adapter = None
            if args.active_record:
                adapter = json.loads(subprocess.check_output(
                    ['ruby', ROOT / 'tests/discourse_reads.rb', str(server.port)], text=True, timeout=180,
                    input=json.dumps(adapter_schema(dump, data['tables'])),
                    env={k: v for k, v in os.environ.items() if not k.startswith('PG')}))
        finally:
            server.kill()
    differences = [r for r in results if not (r['rows_match'] and r['tags_match'])]
    print(json.dumps(dict(trace_sha256=TRACE, dump_sha256=DUMP, tables=data['table_count'],
                          rows=data['row_count'], queries=len(results), differences=differences, adapter=adapter,
                          live_element_names=elements,
                          binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest()), indent=2))
    if len(results) != 25 or any(r['sqlstate'] for r in results):
        raise SystemExit('boot connection incomplete')
    if differences:
        raise SystemExit('captured results differ')


if __name__ == '__main__':
    main()
