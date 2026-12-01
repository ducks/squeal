"""OID values and conversions compared with independent PostgreSQL."""

import struct
from extended_protocol_reference import Client

QUERIES = [f"SELECT '{value}'::oid" for value in [
    '0', '1', '2147483647', '2147483648', '4294967295', '4294967296',
    '-1', '-2147483648', '-2147483649', '-4294967295', '-4294967296',
    '18446744073709551615', '-18446744073709551615', '18446744073709551616',
    '0007', '010', '08', '0x10', '0XFFFFFFFF', '-0x1', '0x', '0b10',
    '', ' ', '+', '-', '+ 1', '  +42  ', '\v42\v', '1 2', '1x', '1_000', '1.0',
    '-0b1', '0B111', '0b', '0b2',
    '999999999999999999999999999999x', '4294967296x', '∞', '１２',
]] + [
    'SELECT 0::oid, 2147483648::oid, 4294967295::oid',
    'SELECT (-1)::int::oid, (-2147483648)::int::oid',
    'SELECT (-1)::bigint::oid',
    'SELECT 4294967296::bigint::oid',
    "SELECT '4294967295'::oid::int, '2147483648'::oid::int, '4294967295'::oid::bigint",
    "SELECT '4294967295'::oid::text, '42'::text::oid",
    "SELECT '4294967295'::oid = (-1)::int, '4294967295'::oid > 2147483647",
    'SELECT 1::oid = 1::bigint, 1::oid <> 2, 1::oid < 2, 1::oid >= 1',
    'SELECT 1::oid IN (1, 2), 1 IN (1::oid, 2), 2 NOT IN (1::oid, NULL)',
    'SELECT COALESCE(NULL::oid, 1), COALESCE(NULL::int, 1::oid)',
    'SELECT NULLIF(1, 1::oid), NULLIF(2, 1::oid)',
    'SELECT GREATEST(1::oid, 2), LEAST(1, 2::oid)',
    'SELECT CASE WHEN true THEN 1::oid ELSE 2 END',
    "SELECT pg_input_is_valid('-1', 'oid'), pg_input_is_valid('4294967296', 'oid')",
    'CREATE TABLE oid_values (id oid, n int, big bigint)',
    "INSERT INTO oid_values VALUES ('4294967295', -1, 4294967295), (1, 1, 1), (NULL, NULL, NULL)",
    'SELECT * FROM oid_values ORDER BY id',
    'SELECT id = n, id = big, COALESCE(id, n), NULLIF(n, id) FROM oid_values ORDER BY id',
    'SELECT a.id, b.id FROM oid_values AS a LEFT JOIN oid_values AS b ON a.id = b.big ORDER BY 1, 2',
    "INSERT INTO oid_values (id) VALUES (-1::int), ('-1'), (4294967295::bigint)",
    "INSERT INTO oid_values (n, big) VALUES ('4294967295'::oid, '4294967295'::oid)",
    'SELECT * FROM oid_values ORDER BY id, n, big',
    'DROP TABLE oid_values',
]

SCRIPTS = [
    '\\t off\n'
    'SELECT 1::oid, COALESCE(NULL::int, 1::oid), NULLIF(2, 1::oid);\n',
    '''CREATE TABLE oid_tx (id oid);
BEGIN;
INSERT INTO oid_tx VALUES (4294967295);
INSERT INTO oid_tx VALUES (-1::bigint);
COMMIT;
SELECT * FROM oid_tx;
DROP TABLE oid_tx;
''',
]


def check_protocol(reference_port, squeal_port):
    cases = []
    for value in [0, 2147483648, 4294967295]:
        for binary in [False, True]:
            for result_binary in [False, True]:
                encoded = struct.pack('!I', value) if binary else str(value).encode()
                cases.append(('SELECT $1', [26], [encoded], [int(binary)], [int(result_binary)]))
    cases += [
        ('SELECT $1', [26], [None], [1], [1]),
        ('SELECT $1', [26], [b'-1'], [], []),
        ('SELECT $1', [26], [b'4294967296'], [], []),
        ('SELECT $1', [26], [b'bad'], [], []),
        ('SELECT $1', [26], [b'\0' * 3], [1], []),
        ('SELECT $1', [26], [b'\0' * 5], [1], []),
        ('SELECT $1 = 1::oid', [], [b'1'], [], []),
        ('SELECT $1 IN (1::oid, 2)', [], [b'2'], [], []),
        ('SELECT COALESCE($1, 1::oid)', [], [None], [], []),
        ('SELECT NULLIF(2, 1::oid)', [], [], [], []),
        ('SELECT GREATEST(1::oid, 2)', [], [], [], []),
        ('SELECT CASE WHEN true THEN 1::oid ELSE 2 END', [], [], [], []),
        ('SELECT NULL::oid::bool', [], [], [], []),
        ('SELECT NULL::bool::oid', [], [], [], []),
    ]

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
            raise AssertionError(f'OID protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    print(f'{len(cases)} OID protocol conversations matched metadata, values and error phases/codes.')
