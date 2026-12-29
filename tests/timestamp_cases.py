"""Reference comparisons for timestamp without time zone, precision and wire values."""

import struct
from extended_protocol_reference import Client
import extended_wire as wire
from wire_server import packet


ISO_VALUES = [
    '2000-01-01', '1970-01-01 00:00:00', '1999-12-31 23:59:59.999999',
    '2000-01-01 00:00:00.000001', '2026-12-02 19:54:59.739126',
    '2024-02-29 12:34:56.123456', '1900-02-28', '2000-02-29',
    '0001-01-01', '0001-01-01 BC', '0002-12-31 23:59:59 BC',
    '294276-12-31 23:59:59.999999', '4713-01-01 BC',
    'infinity', '-infinity',
    '2000-01-01 24:00:00', '2000-01-01 23:59:60',
]

INVALID_ISO = [
    '2023-02-29', '1900-02-29', '2024-13-01', '2024-00-01',
    '2024-01-00', '2024-04-31', '0000-01-01', '294277-01-01',
    '2024-01-01 25:00:00', '2024-01-01 24:00:01',
    '2024-01-01 00:60:00', '2024-01-01 00:00:61',
]

QUERIES = [
    "SELECT NULL::name::timestamp, '2000-01-01'::name::timestamp, '2000-01-01'::timestamp::name",
] + [f"SELECT '{value}'::timestamp" for value in ISO_VALUES + INVALID_ISO] + [
    "SELECT timestamp '2024-02-29 12:34:56.123456', '2024-02-29'::timestamp without time zone",
    "SELECT timestamp(2) '2000-01-01 00:00:00.125'::text",
    "SELECT '2000-01-01 00:00:00.125'::timestamp(2) without time zone",
    "SELECT '2024-02-29 12:34:56.123456'::text::timestamp, '2024-02-29'::varchar::timestamp",
    "SELECT NULL::timestamp, NULL::timestamp(0), NULL::timestamp::text",
    "SELECT 'infinity'::timestamp > '294276-12-31'::timestamp, '-infinity'::timestamp < '4713-01-01 BC'::timestamp",
    "SELECT '2000-01-01'::timestamp = '2000-01-01 00:00:00'::timestamp(0)",
    "SELECT COALESCE(NULL::timestamp(2), '2000-01-01 00:00:00.123'::timestamp(3))",
    "SELECT NULLIF('2000-01-01'::timestamp(2), '2000-01-02'::timestamp(3))",
    "SELECT GREATEST('2000-01-01'::timestamp, '2000-01-02'::timestamp), LEAST(NULL::timestamp, '-infinity'::timestamp)",
    "SELECT '2000-01-01'::timestamp IN ('2000-01-01', '2000-01-02'), '2000-01-01'::timestamp NOT IN ('2000-01-02', NULL)",
    "SELECT timestamp_in('2026-12-02 19:54:59.739126', 0, -1)",
    "SELECT timestamp_in('2000-01-01 00:00:00.125', 1114, 2)",
    "SELECT timestamp_in(NULL, 0, -1), timestamp_in('2000-01-01', NULL, -1), timestamp_in('2000-01-01', 0, NULL)",
    "SELECT timestamp_in('infinity', 0, 7), timestamp_in('-infinity', 0, -2)",
    "SELECT timestamp_in('2000-01-01', 0, 7)",
    "SELECT timestamp_in('2000-01-01', 0, -2)",
    "SELECT pg_input_is_valid('2024-02-29', 'timestamp'), pg_input_is_valid('2023-02-29', 'timestamp')",
    "SELECT pg_input_is_valid('2000-01-01 00:00:00.125', 'timestamp(2)')",
    "SELECT * FROM pg_input_error_info('2023-02-29', 'timestamp')",
    'CREATE TABLE timestamp_values (n int, precise timestamp, rounded timestamp(2))',
    "INSERT INTO timestamp_values VALUES (1, '2000-01-01 00:00:00.125', '2000-01-01 00:00:00.125'), (2, '1999-12-31 23:59:59.875', '1999-12-31 23:59:59.875'), (3, NULL, NULL)",
    "INSERT INTO timestamp_values VALUES (4, '-infinity', '-infinity'), (5, 'infinity', 'infinity')",
    'SELECT * FROM timestamp_values ORDER BY n',
    'SELECT precise, rounded FROM timestamp_values ORDER BY precise',
    'SELECT precise::text, precise::varchar(10) FROM timestamp_values ORDER BY n',
    'SELECT DISTINCT rounded FROM timestamp_values ORDER BY rounded',
    'SELECT a.n, b.n FROM timestamp_values AS a LEFT JOIN timestamp_values AS b ON a.precise = b.rounded ORDER BY a.n, b.n',
    'DROP TABLE timestamp_values',
] + [
    f"SELECT '2000-01-01 00:00:00.123456'::timestamp({p}), '1999-12-31 23:59:59.876544'::timestamp({p})"
    for p in range(7)
] + [
    "SELECT '2000-01-01 00:00:00.5'::timestamp(0), '1999-12-31 23:59:59.5'::timestamp(0)",
    "SELECT '2000-01-01 23:59:59.999999'::timestamp(0)",
    "SELECT '294276-12-31 23:59:59.999999'::timestamp(0)",
    "SELECT timestamp_in('294276-12-31 23:59:59.999999', 0, 0)",
    "SELECT timestamp(2) '2000-01-01 00:00:00.125' = '2000-01-01 00:00:00.125'",
    "SELECT '2000-01-01 00:00:00.125' = timestamp(2) '2000-01-01 00:00:00.125'",
    "SELECT NULLIF(timestamp(2) '2000-01-01 00:00:00.125', '2000-01-01 00:00:00.125')",
    "SELECT NULLIF('2000-01-01 00:00:00.125', timestamp(2) '2000-01-01 00:00:00.125')",
    "SELECT timestamp(2) '2000-01-01 00:00:00.125' IN ('2000-01-01 00:00:00.125', '2000-01-01 00:00:00.14')",
]

SCRIPTS = [
    '''CREATE TABLE timestamp_atomic (n int, value timestamp(3));
INSERT INTO timestamp_atomic VALUES (1, '2000-01-01');
INSERT INTO timestamp_atomic VALUES (2, '2000-01-02'), (3, '2023-02-29');
SELECT * FROM timestamp_atomic ORDER BY n;
BEGIN;
INSERT INTO timestamp_atomic VALUES (4, '2024-02-29 12:34:56.123456');
INSERT INTO timestamp_atomic VALUES (5, '294277-01-01');
SELECT * FROM timestamp_atomic;
ROLLBACK;
SELECT * FROM timestamp_atomic ORDER BY n;
DROP TABLE timestamp_atomic;
''',
    '''SET DateStyle TO 'Postgres, MDY';
SELECT '2024-02-29 12:34:56.123456'::timestamp;
SELECT '2024-02-29 12:34:56.123456'::timestamp::text;
SELECT '0001-01-01 BC'::timestamp;
SET TimeZone TO 'America/Los_Angeles';
SELECT '2024-02-29 12:34:56.123456'::timestamp;
SET DateStyle TO 'ISO, MDY';
SELECT '2024-02-29 12:34:56.123456'::timestamp;
SET TimeZone TO 'UTC';
''',
    '''SET DateStyle TO 'ISO, MDY';
BEGIN;
SET LOCAL DateStyle TO 'Postgres, MDY';
SELECT '2024-02-29 12:34:56.123456'::timestamp::text;
ROLLBACK;
SELECT '2024-02-29 12:34:56.123456'::timestamp::text;
BEGIN;
SET DateStyle TO 'Postgres, MDY';
SELECT '2024-02-29 12:34:56.123456'::timestamp;
ROLLBACK;
SELECT '2024-02-29 12:34:56.123456'::timestamp;
''',
]


def protocol_cases():
    cases = []
    for value in [0, 1, -1, 500000, -500000, -211813488000000000,
                  9223371331199999999, -(1 << 63), (1 << 63) - 1,
                  -211813488000000001, 9223371331200000000]:
        for result_binary in [0, 1]:
            cases.append(('SELECT $1', [1114], [struct.pack('!q', value)], [1], [result_binary]))
    for value in [None, b'', b'\0' * 7, b'\0' * 9]:
        cases.append(('SELECT $1', [1114], [value], [1], [1]))
    for value in [b'2000-01-01', b'1999-12-31 23:59:59.999999', b'infinity', b'-infinity',
                  b'2023-02-29', b'294277-01-01', None, b'\xff', b'2000-01-01\0']:
        for result_binary in [0, 1]:
            cases.append(('SELECT $1', [1114], [value], [0], [result_binary]))
    for precision in range(7):
        for value in [b'2000-01-01 00:00:00.123456', b'1999-12-31 23:59:59.876544']:
            cases.append((f'SELECT $1::timestamp({precision})', [], [value], [], [1]))
    for sql in [
        'SELECT $1::timestamp without time zone',
        "SELECT $1 = '2000-01-01'::timestamp",
        "SELECT COALESCE($1, '2000-01-01'::timestamp)",
        "SELECT NULLIF($1::timestamp(2), '2000-01-02'::timestamp(3))",
        "SELECT $1 IN ('2000-01-01'::timestamp, '2000-01-02'::timestamp)",
        "SELECT timestamp_in($1, 0, 2)",
        "SELECT pg_input_is_valid($1, 'timestamp(2)')",
    ]:
        cases.append((sql, [], [b'2000-01-01'], [], []))
    cases.append(('SELECT timestamp_in($1, $2, $3)', [],
                  [b'2000-01-01 00:00:00.125', b'0', b'2'], [], [1]))
    for sql in [
        'SELECT $1::timestamp(2) = $2::timestamp(3)',
        'SELECT NULLIF($1::timestamp(2), $2::timestamp(3))',
        'SELECT $1::timestamp(2) = $2',
        'SELECT $1 = $2::timestamp(2)',
        'SELECT NULLIF($1::timestamp(2), $2)',
        'SELECT NULLIF($1, $2::timestamp(2))',
        "SELECT $1::timestamp(2) IN ($2, '2000-01-01 00:00:00.14')",
    ]:
        cases.append((sql, [], [b'2000-01-01 00:00:00.125'] * 2, [], []))
    for sql in [
        "SELECT timestamp(2) '2000-01-01 00:00:00.125'::text",
        "SELECT '2000-01-01 12:34:56+02'::timestamp",
        'SELECT NULL::timestamp::int', 'SELECT NULL::int::timestamp',
        'SELECT NULL::timestamp::bool', 'SELECT NULL::bool::timestamp',
    ]:
        cases.append((sql, [], [], [], []))
    return cases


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


def check_protocol(reference_port, squeal_port):
    cases = protocol_cases()
    for case in cases:
        expected, actual = observe(reference_port, *case), observe(squeal_port, *case)
        if actual != expected:
            raise AssertionError(f'timestamp protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    print(f'{len(cases)} timestamp protocol conversations matched metadata, values and error phases/codes.')
    expected = observe_prepared_settings(reference_port)
    actual = observe_prepared_settings(squeal_port)
    assert expected == actual, ('timestamp prepared DateStyle', expected, actual)
    print('1 named timestamp DateStyle execution/rollback conversation matched exactly.')
    if reference_port != squeal_port:
        check_explicit_scope_gaps(reference_port, squeal_port)


def observe_prepared_settings(port):
    client = Client(port)
    records = []
    try:
        def step(data, tags):
            client.sock.sendall(data)
            events = client.read_until(tags)
            assert not any(e['tag'] == 'E' for e in events), events
            records.append([(e['tag'], e['body_hex']) for e in events])

        def query(sql):
            step(packet(b'Q', sql.encode() + b'\0'), {'Z'})

        query("SET DateStyle TO 'ISO, MDY'")
        step(wire.parse('SELECT $1::timestamp::text, $1::timestamp', name=b'timestamp_styles') + packet(b'S'), {'Z'})
        query('BEGIN')
        value = b'2024-02-29 12:34:56.123456'
        step(wire.bind([value], statement=b'timestamp_styles', portal=b'pending') + packet(b'H'), {'2'})
        query("SET LOCAL DateStyle TO 'Postgres, MDY'")
        step(wire.execute(portal=b'pending') + packet(b'S'), {'Z'})
        query('ROLLBACK')
        step(wire.bind([value], statement=b'timestamp_styles') + wire.execute() + packet(b'S'), {'Z'})
        return records
    finally:
        client.close()


def check_explicit_scope_gaps(reference_port, squeal_port):
    # PostgreSQL accepts these forms; Squeal deliberately rejects them rather
    # than claim its bounded ISO codec implements the complete date parser.
    spellings = ['January 1, 2000', '20000101', '2000/01/01',
                 '2000-01-01 00:00:00.0000005',
                 '2000-01-01 00:00:00.0000015', '2000-01-01 23:59:59.9999995']
    queries = [f"SELECT '{value}'::timestamp" for value in spellings]
    queries.append("SELECT '2000-01-01'::timestamp(7)")
    for sql in queries:
        expected = observe(reference_port, sql, [], [], [], [])
        actual = observe(squeal_port, sql, [], [], [], [])
        assert not any(tag == 'E' for tag, _ in expected), (sql, expected)
        assert [(tag, value) for tag, value in actual if tag == 'E'] == [('E', '0A000')], (sql, actual)
    print(f'{len(queries)} explicit timestamp scope gaps asserted, no parity credit: non-ISO/zone spellings, submicrosecond input and declared precision above six.')
