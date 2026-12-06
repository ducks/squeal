#!/usr/bin/env python3
"""Measure a retained schema and probe import dependencies on reference PostgreSQL only."""

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time


PROBES = [
    "SELECT '{}'::int[], array_ndims('{}'::int[]), cardinality('{}'::int[])",
    "SELECT '[0:1]={10,20}'::int[], '[0:1]={10,20}'::int[] = '{10,20}'::int[]",
    "SELECT '{NULL,\"NULL\",\"\"}'::text[]",
    "SELECT '{{1,2},{3,4}}'::int[], array_dims('{{1,2},{3,4}}'::int[])",
    "SELECT '{{1},{2,3}}'::int[]",
    "SELECT '{123,456}'::varchar(2)[]",
    "SELECT '{1,NULL}'::int[] = '{1,NULL}'::int[], '{1,NULL}'::int[] > '{1,2}'::int[]",
    "SELECT encode(array_send('[0:1]={10,NULL}'::int[]), 'hex')",
    "SELECT encode(array_send('{}'::int[]), 'hex')",
    "CREATE TEMP TABLE typed_array (value varchar(2)[]); INSERT INTO typed_array VALUES ('{123}');",
    "CREATE TEMP TABLE defaults_probe (value int DEFAULT 7); INSERT INTO defaults_probe DEFAULT VALUES; INSERT INTO defaults_probe VALUES (NULL); SELECT value FROM defaults_probe ORDER BY value;",
    "CREATE TEMP TABLE defaults_required (value int NOT NULL DEFAULT 7); INSERT INTO defaults_required VALUES (NULL);",
    "CREATE TEMP SEQUENCE probe_seq; BEGIN; SELECT nextval('probe_seq'); ROLLBACK; SELECT nextval('probe_seq');",
    "CREATE TEMP SEQUENCE setval_seq; SELECT setval('setval_seq',42,false); SELECT nextval('setval_seq'), nextval('setval_seq');",
    "CREATE TEMP SEQUENCE rollback_seq; BEGIN; SELECT setval('rollback_seq',42,true); ROLLBACK; SELECT nextval('rollback_seq');",
]


def run(manifest, output):
    raw = manifest.read_bytes()
    schema = json.loads(raw)
    if schema.get('reference_only') is not True or schema.get('server_version') != 180007:
        raise ValueError('requires the retained PostgreSQL 18.7 reference manifest')
    columns = schema['columns']
    arrays = [c for c in columns if c['type_name'].startswith('_')]
    defaults = Counter(c['default_expression'] for c in columns if c['default_expression'])
    report = {
        'reference_only': True,
        'squeal_pass_credit': 0,
        'manifest_sha256': hashlib.sha256(raw).hexdigest(),
        'column_count': len(columns),
        'array_columns': arrays,
        'array_type_counts': dict(sorted(Counter(c['declared_type'] for c in arrays).items())),
        'default_count': sum(defaults.values()),
        'default_expression_counts': dict(sorted(defaults.items())),
        'nextval_defaults': sum(n for expr, n in defaults.items() if expr.startswith('nextval(')),
        'not_null_columns': sum(c['not_null'] == 't' for c in columns),
        'identity_columns': sum(bool(c['identity']) for c in columns),
        'generated_columns': sum(bool(c['generated']) for c in columns),
        'probes': [],
    }
    root = Path(__file__).resolve().parents[2]
    binaries = root / '.cache/reference/install/bin'
    env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
    env.update(LC_ALL='C', TZ='UTC', PGTZ='UTC', PGCONNECT_TIMEOUT='1')
    with tempfile.TemporaryDirectory(prefix='squeal-import-reference-') as tmp:
        data = Path(tmp) / 'data'
        subprocess.run([str(binaries / 'initdb'), '-D', str(data), '--no-locale',
                        '--encoding=UTF8', '--auth=trust', '--username=tester'],
                       env=env, stdout=subprocess.DEVNULL, check=True)
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            port = listener.getsockname()[1]
        with (Path(tmp) / 'server.log').open('w') as log:
            server = subprocess.Popen([str(binaries / 'postgres'), '-D', str(data),
                                       '-h', '127.0.0.1', '-p', str(port),
                                       '-c', 'unix_socket_directories='], env=env, stdout=log, stderr=log)
            try:
                def query(sql):
                    return subprocess.run([str(binaries / 'psql'), '-X', '-w', '-At',
                                           '-v', 'ON_ERROR_STOP=1', '-v', 'VERBOSITY=verbose',
                                           '-h', '127.0.0.1', '-p', str(port), '-U', 'tester',
                                           '-d', 'postgres'], input=sql, env=env,
                                          capture_output=True, text=True, timeout=10)
                deadline = time.monotonic() + 10
                while query('SELECT 1;').returncode:
                    if time.monotonic() >= deadline:
                        raise RuntimeError('reference server did not start')
                    time.sleep(0.05)
                version = query('SHOW server_version_num;')
                if version.stdout.strip() != '180007':
                    raise ValueError('reference version differs from pin')
                for sql in PROBES:
                    result = query(sql)
                    report['probes'].append({'sql': sql, 'exit_code': result.returncode,
                                             'stdout': result.stdout, 'stderr': result.stderr})
            finally:
                server.terminate()
                try:
                    server.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait()
    with output.open('x') as stream:
        json.dump(report, stream, indent=2)
        stream.write('\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    run(args.manifest, args.output)
