"""Pinned pgvector reference observations; no Squeal compatibility credit."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import struct
import sys
import tarfile
import tempfile

from copy_cases import query
from extended_protocol_reference import Client

ROOT = Path(__file__).resolve().parents[1]
PG = ROOT / '.cache/pgvector-reference/install/bin'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    loaded = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(loaded)
    return loaded


def reference(base):
    builder = module('pgvector_builder', ROOT / 'scripts/build-pgvector-reference.py')
    manifest = ROOT / '.cache/pgvector-reference/manifest.json'
    recorded = json.loads(manifest.read_text())
    if recorded['source_sha256'] != builder.PIN['source_sha256']:
        raise AssertionError('pgvector source pin changed')
    builder.verify_files(builder.BASE, recorded['files'])
    bench = module('halfvec_bench', ROOT / 'scripts/bench-compare.py')
    bench.PG = PG
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC')
    server = bench.Server('postgres', base, env)
    server.start()
    try:
        server.client.command('CREATE EXTENSION vector VERSION \'0.8.7\'')
    except BaseException:
        server.kill()
        raise
    return server


def rows(events):
    return [[None if value is None else bytes.fromhex(value).decode()
             for value in event['value_hex']] for event in events if event['tag'] == 'D']


def observe(port):
    client = Client(port)
    records = []
    try:
        catalog_sql = "SELECT oid,typname,typlen,typtype,typelem,typinput,typreceive,typsend,typmodin,typmodout FROM pg_type WHERE typname='halfvec'"
        catalog = query(client, catalog_sql)
        oid = int(rows(catalog)[0][0])
        archive = ROOT / '.cache/pgvector-0.8.7.tar.gz'
        builder = module('pgvector_probe_builder', ROOT / 'scripts/build-pgvector-reference.py')
        assert digest(archive) == builder.PIN['source_sha256'], 'pgvector archive checksum mismatch'
        with tarfile.open(archive, 'r:gz') as tar:
            source = tar.extractfile('pgvector-0.8.7/test/sql/halfvec.sql').read()
        queries = source.decode().split('SELECT unnest', 1)[0].strip().splitlines()
        queries = [sql for sql in queries if sql]
        queries += [
            "SELECT '[0,-0,0x1p-24,0x1.ffcp15]'::halfvec",
            "SELECT '[nan(payload)]'::halfvec",
            "SELECT '[1e-100,-1e-100]'::halfvec",
            "SELECT '[1.00048828125,1.00146484375]'::halfvec",
            "SELECT '[1,2]'::halfvec < '[1,2,0]'::halfvec",
            "SELECT '[1,3]'::halfvec > '[1,2,9]'::halfvec",
            "SELECT '[-0]'::halfvec = '[0]'::halfvec",
            "SELECT NULL::halfvec(3)",
            "SELECT '[1,2]'::text::halfvec",
            "SELECT '[1,2]'::halfvec::text",
            "SELECT halfvec_in('[1,2]',0,2)",
            "SELECT halfvec_in('[1,2]',0,3)",
            "SELECT halfvec_in(NULL,NULL,NULL)",
        ]
        for sql in queries:
            records.append({'kind': 'sql', 'sql': sql, 'events': query(client, sql)})
        values = [
            ('null', None), ('empty', b''), ('short_dimension', b'\0'),
            ('short_reserved', b'\0\1\0'),
            ('zero_dimension', struct.pack('!hh', 0, 0)),
            ('negative_dimension', struct.pack('!hh', -1, 0)),
            ('large_dimension', struct.pack('!hh', 16001, 0)),
            ('reserved', struct.pack('!hhH', 1, 1, 0)),
            ('negative_reserved', struct.pack('!hhH', 1, -1, 0)),
            ('short_element', struct.pack('!hh', 1, 0) + b'\0'),
            ('zero', struct.pack('!hhH', 1, 0, 0)),
            ('negative_zero', struct.pack('!hhH', 1, 0, 0x8000)),
            ('tiny', struct.pack('!hhH', 1, 0, 1)),
            ('nan', struct.pack('!hhH', 1, 0, 0x7e00)),
            ('infinity', struct.pack('!hhH', 1, 0, 0x7c00)),
            ('negative_infinity', struct.pack('!hhH', 1, 0, 0xfc00)),
            ('trailing', struct.pack('!hhHH', 1, 0, 0x3c00, 0)),
            ('mixed', struct.pack('!hhHHHH', 4, 0, 0x3c00, 0x8000, 1, 0x7bff)),
        ]
        for label, value in values:
            for output_format in (0, 1):
                events = client.parse('SELECT $1 AS value', [oid])
                events += client.describe('S')
                bound = client.bind([value], [1], [output_format])
                events += bound
                if not any(e['tag'] == 'E' for e in bound):
                    events += client.describe('P') + client.execute()
                events += client.sync()
                records.append({'kind': 'binary', 'name': label,
                                'input_hex': None if value is None else value.hex(),
                                'output_format': output_format, 'events': events})
        events = client.parse('SELECT $1::halfvec(3) AS value', [oid])
        events += client.describe('S')
        bound = client.bind([b'[1,2]'])
        events += bound
        if not any(e['tag'] == 'E' for e in bound):
            events += client.describe('P') + client.execute()
        events += client.sync()
        records.append({'kind': 'typmod_parameter', 'events': events})
        return {'scope': 'PostgreSQL plus pgvector reference only; zero Squeal or upstream-file pass credit',
                'postgresql': '18.7', 'pgvector': '0.8.7', 'type_oid': oid,
                'catalog': catalog, 'records': records,
                'reference_manifest_sha256': digest(ROOT / '.cache/pgvector-reference/manifest.json'),
                'upstream_halfvec_sql_sha256': hashlib.sha256(source).hexdigest()}
    finally:
        client.close()


def main():
    if len(sys.argv) != 2:
        raise SystemExit('usage: python3 tests/halfvec_reference.py OUTPUT_JSON')
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        try:
            report = observe(server.port)
        finally:
            server.kill()
    output = Path(sys.argv[1])
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open('x') as stream:
        json.dump(report, stream, indent=2)
        stream.write('\n')
    print(f"Recorded {len(report['records'])} pgvector reference observations: {output}")


if __name__ == '__main__':
    main()
