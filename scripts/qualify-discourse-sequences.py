"""Qualify the retained Discourse fixture, including sequence positions and recovery."""
import argparse
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tests'))
from halfvec_reference import reference
from storage import PSQL, Server
from extended_protocol_reference import Client
from extended_transaction_reference import exact
sha = lambda data: hashlib.sha256(data).hexdigest()
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--dump', type=Path, required=True)
parser.add_argument('--manifest', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
args = parser.parse_args()
if args.output.exists():
    parser.error('output already exists')
source = args.dump
manifest_path = args.manifest
text = source.read_text()
manifest = json.loads(manifest_path.read_text())
tables = list(re.finditer('^CREATE TABLE (public\\.[a-z_][a-z_0-9]*) \\(\\n.*?^\\);', text, re.M | re.S))
sequences = list(re.finditer('^CREATE SEQUENCE (public\\.[a-z_][a-z_0-9]*)\\n.*?;', text, re.M | re.S))
enums = list(re.finditer('^CREATE TYPE (public\\.[a-z_][a-z_0-9]*) AS ENUM \\(\\n.*?^\\);', text, re.M | re.S))
ownership = list(re.finditer('^ALTER SEQUENCE public\\.[^\\n]+ OWNED BY [^\\n]+;', text, re.M))
defaults = list(re.finditer('^ALTER TABLE ONLY public\\.[^\\n]+ SET DEFAULT [^\\n]+;', text, re.M))
copies = list(re.finditer('^COPY (public\\.[a-z_][a-z_0-9]*) \\([^\\n]*\\) FROM stdin;\\n.*?^\\\\\\.\\n', text, re.M | re.S))
positions = list(re.finditer("^SELECT pg_catalog.setval\\('(?P<name>public\\.[a-z_][a-z_0-9]*)', (?P<value>-?[0-9]+), (?P<called>true|false)\\);$", text, re.M))
assert len(positions) == 367
assert {m['name'] for m in positions} == {m[1] for m in sequences}
expected = {row['schema'] + '.' + row['name']: row['rows'] for row in manifest['tables']}
assert len(tables) == len(copies) == len(expected) == 401
assert {m[1] for m in copies} == {m[1] for m in tables} == expected.keys()
assert len(sequences) == 367 and len(enums) == 2 and (len(ownership) == 367) and (len(defaults) == 366)
schema = enums + sorted(tables + sequences, key=lambda m: m.start()) + sorted(ownership + defaults, key=lambda m: m.start())
report = {
    'scope': 'Original enum/table/sequence/ownership/default/COPY blocks in transaction batches. Native vector extension installed as a prerequisite; not full dump restore: original extension declarations, functions, views, indexes, added constraints, and triggers omitted explicitly; all original sequence setval statements included. Text row multisets compared without cross-server origin/type-OID parity claims.',
    'binary_sha256': sha((ROOT / 'target/debug/squeal').read_bytes()),
    'script_sha256': sha(Path(__file__).read_bytes()),
    'dump_sha256': sha(source.read_bytes()),
    'manifest_sha256': sha(manifest_path.read_bytes()),
    'checkpoint_every': 1000,
    'expected_tables': 401,
    'expected_rows': sum(expected.values()),
    'sequence_positions': [{'sql': m[0], 'name': m['name'], 'value': int(m['value']), 'is_called': m['called'] == 'true'} for m in positions],
    'copy_blocks': [{'table': m[1], 'sha256': sha(m[0].encode()), 'expected_rows': expected[m[1]]} for m in copies],
}
with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
    base = Path(temporary)
    pg = reference(base)
    sq = None
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')

    def psql(port, sql):
        result = subprocess.run([str(PSQL), '-X', '-w', '-At', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1', '-p', str(port), '-U', 'tester', '-d', 'postgres'], input=sql, text=True, capture_output=True, env=env, timeout=180)
        return {'status': result.returncode, 'stdout': result.stdout, 'stderr': result.stderr}

    def read_rows(port):
        client = Client(port)
        client.sock.settimeout(30)
        records = {}
        try:
            for table, count in expected.items():
                client.events.clear()
                client.send('Q', ('SELECT * FROM ' + table + '\x00').encode())
                rows = []
                frames = 0
                bytes_read = 0
                deadline = time.monotonic() + 30
                columns = None
                while True:
                    remaining = deadline - time.monotonic()
                    assert remaining > 0, ('table response deadline', table)
                    client.sock.settimeout(min(remaining, 5))
                    tag = exact(client.sock, 1)
                    size = struct.unpack('!I', exact(client.sock, 4))[0]
                    assert 4 <= size <= 32 * 1024 * 1024, ('frame bound', table, size)
                    body = exact(client.sock, size - 4)
                    frames += 1
                    bytes_read += size
                    assert frames <= 10010 and bytes_read <= 64 * 1024 * 1024, ('response bound', table, frames, bytes_read)
                    if tag == b'E':
                        raise AssertionError((table, body.decode()))
                    if tag == b'T':
                        columns = struct.unpack('!H', body[:2])[0]
                    elif tag == b'D':
                        fields = struct.unpack('!H', body[:2])[0]
                        assert fields == columns
                        offset = 2
                        values = []
                        for _ in range(fields):
                            assert offset + 4 <= len(body)
                            length = struct.unpack('!i', body[offset:offset + 4])[0]
                            offset += 4
                            assert length >= -1 and (length == -1 or offset + length <= len(body))
                            values.append(None if length == -1 else body[offset:offset + length].hex())
                            if length >= 0:
                                offset += length
                        assert offset == len(body)
                        rows.append(values)
                    elif tag == b'C':
                        assert body == f'SELECT {count}\x00'.encode(), (table, body)
                    elif tag == b'Z':
                        assert body == b'I'
                        break
                    elif tag not in (b'N', b'S'):
                        raise AssertionError(('unexpected frame', table, tag))
                rows = sorted(rows, key=json.dumps)
                assert len(rows) == count, (table, count, len(rows))
                records[table] = {'rows': len(rows), 'text_rows_sha256': sha(json.dumps(rows, separators=(',', ':')).encode())}
        finally:
            client.close()
        return records
    try:
        sq = Server(base / 'squeal', base, checkpoint=1000)
        installed = psql(sq.port, 'CREATE EXTENSION vector;')
        assert installed['status'] == 0, installed
        print('Loading original schema blocks in one transaction', flush=True)
        started = time.monotonic()
        sql = 'BEGIN;\n' + '\n'.join((m[0] for m in schema)) + '\nCOMMIT;\n'
        results = [psql(port, sql) for port in (pg.port, sq.port)]
        assert results[0] == results[1] and results[0]['status'] == 0, results
        report['schema_elapsed_seconds'] = time.monotonic() - started
        print('Loading original COPY blocks', flush=True)
        started = time.monotonic()
        sql = 'BEGIN;\n' + ''.join((m[0] for m in copies)) + 'COMMIT;\n'
        results = [psql(port, sql) for port in (pg.port, sq.port)]
        report['copy_results'] = results
        report['copy_elapsed_seconds'] = time.monotonic() - started
        report['copy_matches'] = results[0] == results[1] and results[0]['status'] == 0
        if report['copy_matches']:
            print('Restoring every original sequence position', flush=True)
            sql = 'BEGIN;\n' + '\n'.join((m[0] for m in positions)) + '\nCOMMIT;\n'
            results = [psql(port, sql) for port in (pg.port, sq.port)]
            assert results[0] == results[1] and results[0]['status'] == 0, results
            report['setval_results'] = results
            report['all_sequence_positions_match'] = True
            print('Comparing all text row multisets', flush=True)
            pg_rows = read_rows(pg.port)
            sq_rows = read_rows(sq.port)
            assert pg_rows == sq_rows
            report['tables'] = sq_rows
            report['all_rows_match'] = True
            sq.kill()
            sq = Server(base / 'squeal', base)
            assert read_rows(sq.port) == pg_rows
            report['all_rows_match_after_restart'] = True
            sql = 'BEGIN;\n' + '\n'.join(("SELECT pg_catalog.nextval('" + m['name'] + "');" for m in positions)) + '\nCOMMIT;\n'
            results = [psql(port, sql) for port in (pg.port, sq.port)]
            assert results[0] == results[1] and results[0]['status'] == 0, results
            report['first_allocations_after_restart'] = results[1]
            sq.kill()
            sq = Server(base / 'squeal', base)
            results = [psql(port, sql) for port in (pg.port, sq.port)]
            assert results[0] == results[1] and results[0]['status'] == 0, results
            report['second_allocations_after_restart'] = results[1]
            report['sequence_allocations_survive_two_restarts'] = True
            assert read_rows(sq.port) == pg_rows
            report['all_rows_unchanged_after_sequence_allocations'] = True
            sq.kill()
            sq = None
            sq = Server(base / 'strict-full-dump', base)
            strict = subprocess.run([str(PSQL), '-X', '-w', '-At', '-v', 'ON_ERROR_STOP=1', '-v', 'VERBOSITY=verbose', '-h', '127.0.0.1', '-p', str(sq.port), '-U', 'tester', '-d', 'postgres', '-f', str(source.resolve())], capture_output=True, text=True, env=env, timeout=180)
            report['strict_full_dump'] = {'status': strict.returncode, 'stdout': strict.stdout, 'stderr': strict.stderr}
            report['full_dump_qualified'] = strict.returncode == 0
        else:
            accepted = sum((line.startswith('COPY ') for line in results[1]['stdout'].splitlines()))
            report['copy_blocks_accepted_before_failure'] = accepted
            report['first_copy_blocker'] = {'table': copies[accepted][1] if accepted < len(copies) else None, 'stderr': results[1]['stderr']}
    finally:
        if sq is not None:
            sq.kill()
        pg.kill()
output = args.output
with output.open('x') as file:
    json.dump(report, file, indent=2)
    file.write('\n')
print(json.dumps({k: v for k, v in report.items() if k not in ('copy_blocks', 'tables', 'copy_results', 'sequence_positions', 'setval_results', 'first_allocations_after_restart', 'second_allocations_after_restart')}, indent=2), flush=True)
