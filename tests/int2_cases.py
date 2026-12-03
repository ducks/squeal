"""Smallint storage, coercion and wire behavior against independent PostgreSQL."""

import struct
from extended_protocol_reference import Client


QUERIES = [f"SELECT '{value}'::smallint" for value in [
    '-32768', '-32767', '-1', '0', '1', '32766', '32767', '-32769', '32768',
    '2147483647', '-2147483648', '9223372036854775807', '-9223372036854775808',
    '0x7fff', '-0x8000', '0x8000', '-0x8001', '0o77777', '-0o100000',
    '0b111111111111111', '-0b1000000000000000', '32_767', '-32_768',
    '0x_7fff', '0o_77777', '0b_1', '00012', ' +42\v\t\r\n',
    '', ' ', '+', '-', '1_', '_1', '1__0', '0x', '0x_', '0o8', '0b2',
    '1 2', '32768x', '999999999999999999x', '1.0', '１２', '\u00a01',
]] + [
    'SELECT smallint \'42\', int2 \'-42\', NULL::smallint',
    'SELECT (-32768)::int2::int, 32767::smallint::bigint',
    'SELECT (-32768)::bigint::smallint, 32767::integer::int2',
    'SELECT 32768::integer::smallint',
    'SELECT (-32769)::bigint::smallint',
    "SELECT '42'::text::int2, '-42'::name::smallint, 42::smallint::text",
    'SELECT (-1)::smallint::oid, (-32768)::smallint::oid',
    'SELECT 60::smallint::regproc, (-1)::smallint::regproc',
    'SELECT 1::smallint = 1, 1 = 1::smallint, 2::bigint > 1::smallint',
    'SELECT (-1)::smallint = 4294967295::oid, 60::smallint = \'booleq\'::regproc',
    'SELECT 1::smallint IN (1, 2::bigint), 2 IN (1::smallint, 2::smallint)',
    'SELECT 2::smallint NOT IN (1::smallint, NULL::smallint)',
    'SELECT COALESCE(NULL::smallint, 1::smallint), COALESCE(NULL::smallint, 2)',
    'SELECT COALESCE(NULL::int, 1::smallint), COALESCE(NULL::smallint, 2::bigint)',
    'SELECT COALESCE(NULL::smallint, 60::oid), COALESCE(NULL::smallint, \'booleq\'::regproc)',
    'SELECT NULLIF(1::smallint, 2::int), NULLIF(1::smallint, 1::bigint)',
    'SELECT GREATEST(1::smallint, 2::smallint), LEAST(1::smallint, 2::bigint)',
    'SELECT CASE WHEN true THEN 1::smallint ELSE 2 END',
    "SELECT int2in('-32768'), int2in('32767'), int2in(NULL)",
    "SELECT pg_input_is_valid('32767', 'int2'), pg_input_is_valid('32768', 'smallint')",
    "SELECT * FROM pg_input_error_info('32768', 'int2')",
    "SELECT * FROM pg_input_error_info('1x', 'smallint')",
    'CREATE TABLE int2_values (n smallint, label text, i int, b bigint)',
    "INSERT INTO int2_values VALUES (-32768, 'minimum', -32768, -32768), (32767, 'maximum', 32767, 32767), (NULL, 'null', NULL, NULL)",
    "INSERT INTO int2_values (n, label) VALUES (1::bigint, 'bigint'), ('2', 'unknown'), (3::int, 'integer')",
    'SELECT * FROM int2_values ORDER BY n, label',
    'SELECT n = i, n = b, COALESCE(n, i), NULLIF(n, b) FROM int2_values ORDER BY n, label',
    'SELECT DISTINCT n FROM int2_values ORDER BY n',
    'SELECT a.n, b.n FROM int2_values AS a LEFT JOIN int2_values AS b ON a.n = b.i ORDER BY 1, 2',
    'SELECT n FROM int2_values ORDER BY n LIMIT 2::smallint OFFSET 1::smallint',
    'DROP TABLE int2_values',
]

SCRIPTS = [
    '\\t off\nSELECT 1::smallint, int2in(\'42\'), COALESCE(NULL::smallint, 1::smallint), NULLIF(1::smallint, 2::bigint);\n',
    '''CREATE TABLE int2_atomic (n smallint);
INSERT INTO int2_atomic VALUES (7);
INSERT INTO int2_atomic VALUES (8), (32768);
SELECT * FROM int2_atomic ORDER BY n;
BEGIN;
INSERT INTO int2_atomic VALUES (9);
INSERT INTO int2_atomic VALUES (-32769);
SELECT * FROM int2_atomic;
ROLLBACK;
SELECT * FROM int2_atomic ORDER BY n;
DROP TABLE int2_atomic;
''',
]


def check_protocol(reference_port, squeal_port):
    cases = []
    for value in [-32768, -1, 0, 1, 32767]:
        for binary in [0, 1]:
            for result_binary in [0, 1]:
                payload = struct.pack('!h', value) if binary else str(value).encode()
                cases.append(('SELECT $1', [21], [payload], [binary], [result_binary]))
    for value in [None, b'', b'\0', b'\0' * 3, b'\0' * 4]:
        cases.append(('SELECT $1', [21], [value], [1], [1]))
    for value in [None, b'32768', b'-32769', b'bad', b'0x7fff', b'-0x8000', b'32_767', b'\xff', b'1\0']:
        cases.append(('SELECT $1', [21], [value], [0], [0]))
    for sql in [
        'SELECT $1::smallint', 'SELECT $1 = 1::smallint',
        'SELECT $1 IN (1::smallint, 2::smallint)',
        'SELECT COALESCE($1, 1::smallint)', 'SELECT NULLIF($1::smallint, 2::bigint)',
        'SELECT COALESCE($1::smallint, 2)', 'SELECT COALESCE($1::smallint, 2::bigint)',
        'SELECT GREATEST($1::smallint, 2::smallint)',
        'SELECT CASE WHEN true THEN $1::smallint ELSE 2 END',
        'SELECT NULLIF($1::smallint, 2::oid)',
        'SELECT NULLIF(2::bigint, $1::smallint)',
        'SELECT $1::smallint IN (1, 2::bigint)',
    ]:
        cases.append((sql, [], [b'1'], [], []))
    for sql in [
        'SELECT NULL::smallint::bool', 'SELECT NULL::bool::smallint',
        'SELECT NULL::oid::smallint', 'SELECT NULL::regproc::smallint',
        'SELECT NULL::smallint::"char"', 'SELECT NULL::"char"::smallint',
    ]:
        cases.append((sql, [], [], [], []))

    def observe(port, sql, oids, values, formats, results):
        client = Client(port)
        try:
            client.events.clear()
            for step in [lambda: client.parse(sql, oids), lambda: client.describe('S'),
                         lambda: client.bind(values, formats, results),
                         lambda: client.describe('P'), lambda: client.execute()]:
                if step()[-1]['tag'] == 'E':
                    break
            client.sync()
            return [(e['tag'], e['fields']['C'] if e['tag'] == 'E' else e['body_hex'])
                    for e in client.events if e['direction'] == 'backend']
        finally:
            client.close()

    for case in cases:
        expected, actual = observe(reference_port, *case), observe(squeal_port, *case)
        if actual != expected:
            raise AssertionError(f'int2 protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    print(f'{len(cases)} int2 protocol conversations matched metadata, values and error phases/codes.')
