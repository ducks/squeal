"""Compare generic SQL behavior with independent real PostgreSQL and Squeal servers."""
import os
import socket
import sys
import subprocess
import tempfile
import time
from pathlib import Path
import minmax_cases
import nullif_cases
import join_cases
import order_cases
import distinct_cases
import case_cases
import in_cases
import left_join_cases
import oid_cases
import name_cases
import char_cases
import regproc_cases
import input_function_cases
import catalog_cases
import write_cases
import int2_cases
import varchar_cases
import timestamp_cases
import float8_cases
import namespace_cases
import copy_cases
import bytea_cases
import unary_cases
import date_cases
import inet_cases
import json_cases
import jsonb_cases
import array_cases
import array_randomized_cases
import not_null_cases
import default_cases
import sequence_cases
import sequence_value_cases
import sequence_default_cases
import alter_default_cases
import sequence_ownership_cases
import regclass_cases
import named_not_null_cases
import timestamptz_cases
import current_timestamp_cases
import numeric_cases
import check_cases
import wide_cases
import tsvector_cases
import uuid_cases
import numeric_typmod_cases
import random_uuid_cases
import int4range_cases
import enum_cases

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / '.cache/reference/install/bin'


def port():
    with socket.socket() as listener:
        listener.bind(('127.0.0.1', 0))
        return listener.getsockname()[1]


def check():
    processes = []
    logs = []
    with tempfile.TemporaryDirectory(prefix='squeal-differential-') as tmp:
        env = {k: v for k, v in os.environ.items() if not k.startswith('PG')}
        env.update(HOME=tmp, LC_ALL='C', TZ='UTC', PGTZ='UTC', PGCONNECT_TIMEOUT='1')
        reference_port, squeal_port = port(), port()
        data = Path(tmp) / 'reference'
        subprocess.run([str(BIN / 'initdb'), '-D', str(data), '--no-locale',
                        '--encoding=UTF8', '--auth=trust', '--username=tester'],
                       env=env, stdout=subprocess.DEVNULL, check=True)

        def query(number, sql, script=False):
            result = subprocess.run(
                [str(BIN / 'psql'), '-X', '-w', '-At', '-h', '127.0.0.1',
                 '-p', str(number), '-U', 'tester', '-d', 'postgres'] + ([] if script else ['-c', sql]),
                input=sql if script else None, env=env, capture_output=True, text=True, timeout=10,
            )
            return result.returncode, result.stdout, result.stderr

        try:
            commands = [
                [str(BIN / 'postgres'), '-D', str(data), '-h', '127.0.0.1', '-p', str(reference_port), '-c', 'unix_socket_directories='],
                [str(ROOT / 'target/debug/squeal'), '--listen', f'127.0.0.1:{squeal_port}'],
            ]
            for index, command in enumerate(commands):
                log = open(Path(tmp) / f'{index}.log', 'w')
                logs.append(log)
                processes.append(subprocess.Popen(command, env=env, stdout=log, stderr=log))
            for number in [reference_port, squeal_port]:
                deadline = time.monotonic() + 10
                while query(number, 'SELECT 1')[0] != 0:
                    if time.monotonic() >= deadline:
                        raise AssertionError('server did not become ready')
                    time.sleep(0.05)
            if '--copy-only' in sys.argv:
                copy_cases.check_protocol(reference_port, squeal_port)
                return
            if '--current-timestamp-only' in sys.argv:
                current_timestamp_cases.check_protocol(reference_port,squeal_port)
                timestamptz_cases.check_protocol(reference_port,squeal_port)
                return
            queries = [
                'CREATE TABLE sensors (name text, enabled bool, seq int)',
                "INSERT INTO sensors VALUES ('A', true, 9), ('B', false, 4), ('C', null, 2)",
                'SELECT name, enabled IS UNKNOWN, NOT enabled FROM sensors ORDER BY seq',
                'SELECT name FROM sensors WHERE enabled OR enabled IS UNKNOWN ORDER BY name DESC',
                'SELECT a.name, b.name FROM sensors AS a, sensors AS b WHERE a.enabled <> b.enabled ORDER BY a.name, b.name',
                "INSERT INTO sensors VALUES ('rolled back', false, 1), ('invalid', bool 'bogus', 8)",
                'SELECT * FROM sensors ORDER BY seq',
                "SELECT 'ye'::boolean, 'of'::boolean, true::text, 23::boolean",
                "SELECT 'not really'::text::boolean",
                "SELECT pg_input_is_valid('perhaps', 'bool')",
                "SELECT * FROM pg_input_error_info('perhaps', 'bool')",
                "SELECT * FROM pg_input_error_info(null, 'bool')",
                "SELECT pg_input_is_valid(null, 'bool')",
                "SELECT false AND 'invalid'::text::bool, true OR 'invalid'::text::bool",
                'SELECT 8 IS NULL, null IS NULL, null IS NOT UNKNOWN',
                'CREATE TABLE "Odd Name" ("true" boolean, "a b" text)',
                "INSERT INTO \"Odd Name\" VALUES (false, 'O''Reilly')",
                'SELECT "true", "a b" FROM "Odd Name"',
                'DROP TABLE "Odd Name"',
                'DROP TABLE sensors',
                'CREATE TABLE pages (n int, label text)',
                "INSERT INTO pages VALUES (4, 'four'), (2, 'two'), (2, 'second'), (9, 'nine'), (NULL, 'null')",
                'SELECT * FROM pages ORDER BY n, label LIMIT 2',
                'SELECT * FROM pages ORDER BY n, label LIMIT 2 OFFSET 1',
                'SELECT * FROM pages ORDER BY n, label OFFSET 1 LIMIT 2',
                'SELECT * FROM pages WHERE n > 2 ORDER BY n DESC LIMIT 1',
                'SELECT * FROM pages ORDER BY n DESC, label LIMIT ALL OFFSET 2',
                'SELECT * FROM pages ORDER BY n, label LIMIT NULL OFFSET NULL',
                'SELECT * FROM pages ORDER BY n, label LIMIT NULL::bigint OFFSET 2::bigint',
                "SELECT * FROM pages ORDER BY n, label LIMIT '2' OFFSET '1'",
                'SELECT * FROM pages ORDER BY n, label LIMIT 0',
                'SELECT * FROM pages ORDER BY n, label OFFSET 100',
                'SELECT * FROM pages ORDER BY n, label LIMIT 9223372036854775807 OFFSET 9223372036854775807',
                'SELECT * FROM pages ORDER BY n, label LIMIT 9223372036854775807 OFFSET 1',
                'SELECT 8 LIMIT 1 OFFSET 0',
                'SELECT 8 LIMIT 0',
                'SELECT 8 OFFSET 1',
                'SELECT * FROM pages LIMIT -1',
                'SELECT * FROM pages LIMIT -9223372036854775808',
                'SELECT * FROM pages OFFSET -1',
                'SELECT * FROM pages LIMIT 0 OFFSET -1',
                'SELECT * FROM pages WHERE false LIMIT -1',
                'SELECT * FROM pages LIMIT true',
                'SELECT * FROM pages LIMIT NULL::boolean',
                "SELECT * FROM pages OFFSET '1'::text",
                'SELECT * FROM pages LIMIT n',
                'SELECT * FROM pages OFFSET n::bigint',
                "SELECT * FROM pages LIMIT 'invalid'",
                "SELECT * FROM pages LIMIT '9223372036854775808'",
                "SELECT * FROM pages OFFSET '-9223372036854775809'",
                "SELECT label::int FROM pages LIMIT 0",
                "SELECT n FROM pages WHERE label::int = 1 LIMIT 0",
                'SELECT a.n, b.n FROM pages AS a, pages AS b WHERE a.n < b.n ORDER BY a.n, b.n LIMIT 2 OFFSET 1',
                'DROP TABLE pages',
                'CREATE TABLE lazy_page (n int, value text)',
                "INSERT INTO lazy_page VALUES (1, '1'), (2, 'invalid')",
                'SELECT value::int FROM lazy_page ORDER BY n LIMIT 1',
                'SELECT value::int FROM lazy_page ORDER BY n DESC LIMIT 1 OFFSET 1',
                'SELECT value::int FROM lazy_page ORDER BY n DESC OFFSET 10',
                'SELECT value FROM lazy_page WHERE value::int = 1 LIMIT 1',
                'DROP TABLE lazy_page',
                'SELECT COALESCE(NULL), COALESCE(NULL, NULL)',
                "SELECT COALESCE(NULL, 'fallback'), COALESCE('first', 'second')",
                'SELECT COALESCE(NULL, false, true), COALESCE(NULL, 0, 9)',
                'SELECT COALESCE(NULL::int, 2147483648), COALESCE(1, NULL::bigint)',
                'SELECT COALESCE(NULL::bigint, 1), COALESCE(NULL::int, NULL::bigint)',
                "SELECT COALESCE('2', 1), COALESCE(NULL, 't', false)",
                'SELECT COALESCE(NULL, COALESCE(NULL, 12))',
                'SELECT COALESCE(1, true)',
                "SELECT COALESCE(NULL::text, 1)",
                "SELECT COALESCE(1, 'bad')",
                'SELECT COALESCE(1, missing)',
                'SELECT COALESCE()',
                'SELECT 9 LIMIT COALESCE(NULL::bigint, 1)',
                'CREATE TABLE fallbacks (n int, a int, b bigint, label text)',
                "INSERT INTO fallbacks VALUES (1, NULL, 9, 'first'), (2, 0, NULL, 'bad'), (3, NULL, NULL, NULL)",
                'SELECT n, COALESCE(a, b, -1) FROM fallbacks ORDER BY n',
                "SELECT n FROM fallbacks WHERE COALESCE(a, b, 0) = 0 ORDER BY n",
                'SELECT n FROM fallbacks ORDER BY COALESCE(a, b, -1), n LIMIT 2',
                "SELECT COALESCE(a, label::int) FROM fallbacks WHERE n = 2",
                "SELECT COALESCE(a, label::int) FROM fallbacks WHERE n = 1",
                'SELECT * FROM fallbacks LIMIT COALESCE(a, 1)',
                'SELECT COALESCE(a, b) FROM fallbacks WHERE false',
                "INSERT INTO fallbacks VALUES (4, COALESCE(NULL, 8), NULL, 'ok'), (5, COALESCE(NULL, 'bad'::text::int), NULL, 'no')",
                'SELECT n FROM fallbacks ORDER BY n',
                'DROP TABLE fallbacks',
                'CREATE TABLE keyword_columns (coalesce int)',
                'INSERT INTO keyword_columns VALUES (7)',
                'SELECT coalesce, COALESCE(coalesce, 0) FROM keyword_columns',
                'DROP TABLE keyword_columns',
            ]
            queries.extend(nullif_cases.QUERIES)
            queries.extend(minmax_cases.QUERIES)
            queries.extend(join_cases.QUERIES)
            queries.extend(order_cases.QUERIES)
            queries.extend(distinct_cases.QUERIES)
            queries.extend(case_cases.QUERIES)
            queries.extend(in_cases.QUERIES)
            queries.extend(left_join_cases.QUERIES)
            queries.extend(oid_cases.QUERIES)
            queries.extend(name_cases.QUERIES)
            queries.extend(char_cases.QUERIES)
            queries.extend(regproc_cases.QUERIES)
            queries.extend(input_function_cases.QUERIES)
            queries.extend(catalog_cases.QUERIES)
            queries.extend(write_cases.QUERIES)
            queries.extend(int2_cases.QUERIES)
            queries.extend(varchar_cases.QUERIES)
            queries.extend(timestamp_cases.QUERIES)
            queries.extend(float8_cases.QUERIES)
            queries.extend(namespace_cases.QUERIES)
            queries.extend(bytea_cases.QUERIES)
            queries.extend(unary_cases.QUERIES)
            queries.extend(date_cases.QUERIES)
            queries.extend(inet_cases.QUERIES)
            queries.extend(json_cases.QUERIES)
            queries.extend(jsonb_cases.QUERIES)
            queries.extend(array_cases.QUERIES)
            queries.extend(not_null_cases.QUERIES)
            queries.extend(default_cases.QUERIES)
            queries.extend(sequence_cases.QUERIES)
            queries.extend(sequence_value_cases.QUERIES)
            queries.extend(sequence_default_cases.QUERIES)
            queries.extend(alter_default_cases.QUERIES)
            queries.extend(sequence_ownership_cases.QUERIES)
            queries.extend(regclass_cases.QUERIES)
            queries.extend(named_not_null_cases.QUERIES)
            queries.extend(timestamptz_cases.QUERIES)
            queries.extend(current_timestamp_cases.QUERIES)
            queries.extend(numeric_cases.QUERIES)
            queries.extend(check_cases.QUERIES)
            queries.extend(wide_cases.QUERIES)
            queries.extend(tsvector_cases.QUERIES)
            queries.extend(uuid_cases.QUERIES)
            queries.extend(numeric_typmod_cases.QUERIES)
            queries.extend(random_uuid_cases.QUERIES)
            queries.extend(int4range_cases.QUERIES)
            queries.extend(enum_cases.QUERIES)
            for a in ['true', 'false', 'null']:
                for b in ['true', 'false', 'null']:
                    queries.append(f'SELECT ({a}) AND ({b}), ({a}) OR ({b}), NOT ({a})')
            focused = regclass_cases if '--regclass-only' in sys.argv else sequence_ownership_cases if '--sequence-ownership-only' in sys.argv else alter_default_cases if '--alter-defaults-only' in sys.argv else sequence_default_cases if '--sequence-defaults-only' in sys.argv else array_cases if '--array-only' in sys.argv else json_cases if '--json-only' in sys.argv else jsonb_cases if '--jsonb-only' in sys.argv else not_null_cases if '--not-null-only' in sys.argv else default_cases if '--defaults-only' in sys.argv else sequence_cases if '--sequences-only' in sys.argv else sequence_value_cases if '--sequence-values-only' in sys.argv else None
            if '--named-not-null-only' in sys.argv:
                focused = named_not_null_cases
            if '--enums-only' in sys.argv:
                focused = enum_cases
            if '--int4range-only' in sys.argv:
                focused = int4range_cases
            if '--random-uuid-only' in sys.argv:
                focused = random_uuid_cases
            if '--numeric-typmods-only' in sys.argv:
                focused = numeric_typmod_cases
            if '--uuid-only' in sys.argv:
                focused = uuid_cases
            if '--tsvector-only' in sys.argv:
                focused = tsvector_cases
            if '--wide-only' in sys.argv:
                focused = wide_cases
            if '--checks-only' in sys.argv:
                focused = check_cases
            if '--numeric-only' in sys.argv:
                focused = numeric_cases
            if '--timestamptz-only' in sys.argv:
                focused = timestamptz_cases
            if focused is not None:
                queries = focused.QUERIES
            for sql in queries:
                expected, actual = query(reference_port, sql), query(squeal_port, sql)
                if expected != actual:
                    raise AssertionError(f'{sql}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
            print(f'{len(queries)} differential statements matched PostgreSQL exactly.')
            if focused is not None:
                focused.check_protocol(reference_port, squeal_port)
                if focused is array_cases:
                    array_randomized_cases.check_protocol(reference_port, squeal_port)
                for script in focused.SCRIPTS:
                    expected = query(reference_port, script, script=True)
                    actual = query(squeal_port, script, script=True)
                    assert actual == expected, (script, expected, actual)
                print(f'{focused.__name__} persistent scripts matched PostgreSQL exactly.')
                return
            in_cases.check_protocol(reference_port, squeal_port)
            left_join_cases.check_protocol(reference_port, squeal_port)
            oid_cases.check_protocol(reference_port, squeal_port)
            name_cases.check_protocol(reference_port, squeal_port)
            char_cases.check_protocol(reference_port, squeal_port)
            regproc_cases.check_protocol(reference_port, squeal_port)
            input_function_cases.check_protocol(reference_port, squeal_port)
            catalog_cases.check_protocol(reference_port, squeal_port)
            int2_cases.check_protocol(reference_port, squeal_port)
            varchar_cases.check_protocol(reference_port, squeal_port)
            timestamp_cases.check_protocol(reference_port, squeal_port)
            float8_cases.check_protocol(reference_port, squeal_port)
            float8_cases.check_formatting(reference_port, squeal_port)
            namespace_cases.check_protocol(reference_port, squeal_port)
            copy_cases.check_protocol(reference_port, squeal_port)
            bytea_cases.check_protocol(reference_port, squeal_port)
            unary_cases.check_protocol(reference_port, squeal_port)
            date_cases.check_protocol(reference_port, squeal_port)
            inet_cases.check_protocol(reference_port, squeal_port)
            json_cases.check_protocol(reference_port, squeal_port)
            jsonb_cases.check_protocol(reference_port, squeal_port)
            array_cases.check_protocol(reference_port, squeal_port)
            array_randomized_cases.check_protocol(reference_port, squeal_port)
            not_null_cases.check_protocol(reference_port, squeal_port)
            default_cases.check_protocol(reference_port, squeal_port)
            sequence_cases.check_protocol(reference_port, squeal_port)
            sequence_value_cases.check_protocol(reference_port, squeal_port)
            sequence_default_cases.check_protocol(reference_port, squeal_port)
            alter_default_cases.check_protocol(reference_port, squeal_port)
            sequence_ownership_cases.check_protocol(reference_port, squeal_port)
            regclass_cases.check_protocol(reference_port, squeal_port)
            named_not_null_cases.check_protocol(reference_port, squeal_port)
            timestamptz_cases.check_protocol(reference_port, squeal_port)
            current_timestamp_cases.check_protocol(reference_port, squeal_port)
            numeric_cases.check_protocol(reference_port, squeal_port)
            check_cases.check_protocol(reference_port, squeal_port)
            wide_cases.check_protocol(reference_port, squeal_port)
            tsvector_cases.check_protocol(reference_port, squeal_port)
            uuid_cases.check_protocol(reference_port, squeal_port)
            numeric_typmod_cases.check_protocol(reference_port, squeal_port)
            random_uuid_cases.check_protocol(reference_port, squeal_port)
            int4range_cases.check_protocol(reference_port, squeal_port)
            enum_cases.check_protocol(reference_port, squeal_port)
            transaction_script = '''BEGIN;
CREATE TABLE tx_compare (n int);
INSERT INTO tx_compare VALUES (11);
COMMIT;
BEGIN;
INSERT INTO tx_compare VALUES (12);
DROP TABLE tx_compare;
ROLLBACK;
SELECT n FROM tx_compare;
BEGIN;
INSERT INTO tx_compare VALUES (13);
SELECT 'bad'::text::bool;
SELECT n FROM tx_compare;
COMMIT;
SELECT n FROM tx_compare;
BEGIN;
INSERT INTO tx_compare VALUES (14);
SELECT n FROM tx_compare LIMIT -1;
SELECT n FROM tx_compare;
COMMIT;
SELECT n FROM tx_compare ORDER BY n LIMIT 1;
BEGIN;
INSERT INTO tx_compare VALUES (COALESCE(NULL, 15));
SELECT COALESCE(NULL::int, 'bad'::text::int);
COMMIT;
SELECT n FROM tx_compare ORDER BY n;
ROLLBACK;
DROP TABLE tx_compare;
'''
            expected = query(reference_port, transaction_script, script=True)
            actual = query(squeal_port, transaction_script, script=True)
            if actual != expected:
                raise AssertionError(f'Transaction script mismatch\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
            print('Persistent-session transaction script matched PostgreSQL exactly.')
            labels = '\\t off\nSELECT COALESCE(NULL, 1), COALESCE(NULL, 1)::bigint::text;\n'
            expected, actual = query(reference_port, labels, script=True), query(squeal_port, labels, script=True)
            if actual != expected:
                raise AssertionError(f'Result labels mismatch\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
            print('COALESCE result labels matched PostgreSQL exactly.')
            for cases in [nullif_cases, minmax_cases, join_cases, order_cases, distinct_cases, case_cases, left_join_cases, oid_cases, name_cases, char_cases, regproc_cases, input_function_cases, catalog_cases, int2_cases, varchar_cases, timestamp_cases, float8_cases, namespace_cases, copy_cases, bytea_cases, date_cases, inet_cases, json_cases, jsonb_cases, array_cases, not_null_cases, default_cases, sequence_cases, sequence_value_cases, sequence_default_cases, alter_default_cases, sequence_ownership_cases, regclass_cases, named_not_null_cases, timestamptz_cases, enum_cases]:
                for script in cases.SCRIPTS:
                    if script.startswith('\\'):
                        assert script.startswith('\\t off\n'), repr(script)
                    expected, actual = query(reference_port, script, script=True), query(squeal_port, script, script=True)
                    if script.startswith('\\') and (expected[0] != 0 or expected[2] or not expected[1]):
                        raise AssertionError(f'Invalid reference header probe: {expected!r}')
                    if actual != expected:
                        raise AssertionError(f'{cases.__name__} script mismatch\n{script}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
                print(f'{cases.__name__}: {len(cases.SCRIPTS)} scripts matched PostgreSQL exactly.')
        finally:
            for process in processes:
                if process.poll() is None:
                    process.terminate()
            for process in processes:
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                    raise
            for log in logs:
                log.close()


if __name__ == '__main__':
    check()
