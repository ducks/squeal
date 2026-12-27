"""PostgreSQL reference comparisons for double precision values and settings."""

import struct
import random
import socket
from extended_protocol_reference import Client
import extended_wire as wire
from wire_server import packet


VALUES = ['0', '-0', '+0', '1.25', '-2.5', '.5', '1.', '1e3', '1E-3',
          '  -1.25  ', 'NaN', 'nan', '+NaN', '-NaN', 'Infinity', '-Infinity',
          '+inf', '0x1.8p+1', '-0x1p-2', '5e-324', '2.2250738585072014e-308',
          '1.7976931348623157e308', '9007199254740993', '1.0000000000000002']
INVALID = ['', ' ', 'abc', '1.2.3', '1e', '1_000', 'NaNx', '1e309', '-1e309',
           '1e-400', '-1e-400', '0x1p1024', '0x1p-1075']
QUERIES = [f"SELECT '{value}'::float8" for value in VALUES + INVALID] + [
    "SELECT 2^31 - 1, 2^3^2, -2^2, 2^(-2), 2^3::float8, NULL::int^2",
    "SELECT LEAST(2147483647::bigint + 100, 2^31 - 1), LEAST(1::bigint + 5, 2^31 - 1)",
    "SELECT 'NaN'::float8^0, 1^'NaN'::float8, 'Infinity'::float8^(-2), 0^0",
    "SELECT 0^(-1)",
    "SELECT (-2)^'0.5'::float8",
    "SELECT 2^1024",
    "SELECT 2^(-1075)",
    "SELECT '1e308'::float8 - '-1e308'::float8",
    "SELECT double precision '1.25', float8 '-0', NULL::double precision",
    "SELECT float8in('1.25'), float8in(NULL)",
    "SELECT pg_input_is_valid('1.25', 'float8'), pg_input_is_valid('1e309', 'double precision')",
    "SELECT * FROM pg_input_error_info('1e-400', 'float8')",
    "SELECT 'NaN'::float8 = 'NaN'::float8, 'NaN'::float8 > 'Infinity'::float8, 'NaN'::float8 < 'Infinity'::float8",
    "SELECT '-0'::float8 = '0'::float8, '-0'::float8::text, '0'::float8::text",
    "SELECT '1.25'::text::float8, '-2.5'::varchar::float8, 'NaN'::name::float8",
    "SELECT '1.25'::float8::text, '-2.5'::float8::varchar(3), 'NaN'::float8::name",
    'SELECT 32767::int2::float8, 2147483647::int4::float8, 9223372036854775807::int8::float8',
    "SELECT COALESCE(NULL::float8, 2), COALESCE(NULL::int2, '2.5'::float8)",
    "SELECT CASE WHEN true THEN 1 ELSE '2.5'::float8 END",
    "SELECT GREATEST('NaN'::float8, 1), LEAST('Infinity'::float8, -1)",
    "SELECT NULLIF(1, '1'::float8), NULLIF('2.5'::float8, 2), NULLIF('NaN'::float8, 'NaN'::float8)",
    "SELECT 'NaN'::float8 IN ('NaN', 'Infinity'), '1.5'::float8 NOT IN (1, 2), '1.5'::float8 IN (1, NULL)",
    'CREATE TABLE float8_values (n int, value double precision)',
    "INSERT INTO float8_values VALUES (1, '-Infinity'), (2, '-0'), (3, '0'), (4, '1.25'), (5, 'Infinity'), (6, 'NaN'), (7, NULL)",
    'SELECT * FROM float8_values ORDER BY n',
    'SELECT * FROM float8_values ORDER BY value, n',
    'SELECT DISTINCT value FROM float8_values ORDER BY value',
    'SELECT a.n, b.n FROM float8_values AS a JOIN float8_values AS b ON a.value = b.value ORDER BY a.n, b.n',
    "INSERT INTO float8_values VALUES (8, '42'), (9, '1e309')",
    'SELECT * FROM float8_values ORDER BY n',
    'DROP TABLE float8_values',
] + [f"SELECT '{value}'::float8::{typ}" for typ, values in [
    ('int2', ['2.5', '3.5', '-2.5', '-3.5', '32767.4', '32767.5', '-32768.5', '-32768.6']),
    ('int4', ['2.5', '3.5', '-2.5', '-3.5', '2147483647.4', '2147483647.5', '-2147483648.5', '-2147483648.6']),
    ('int8', ['2.5', '3.5', '-2.5', '-3.5', '9223372036854774784', '9223372036854775808', '-9223372036854775808', '-9223372036854777856']),
] for value in values + ['NaN', 'Infinity', '-Infinity']] + [
    'SELECT NULL::float8::bool', 'SELECT NULL::bool::float8',
]

SCRIPTS = [
    '\n'.join(f"SET extra_float_digits = {digits}; SELECT '1.2345678901234567'::float8, '1.0000000000000002'::float8, '-0'::float8, '5e-324'::float8, '1e20'::float8;" for digits in [-15, -5, -1, 0, 1, 2, 3]) + '\nRESET extra_float_digits;\n',
    """SHOW extra_float_digits;
SET extra_float_digits = 0;
BEGIN;
SET LOCAL extra_float_digits = -5;
SHOW extra_float_digits;
SELECT '1.2345678901234567'::float8::text;
ROLLBACK;
SHOW extra_float_digits;
SELECT '1.2345678901234567'::float8::text;
RESET extra_float_digits;
SET extra_float_digits = -16;
SET extra_float_digits = 4;
SHOW extra_float_digits;
""",
    """CREATE TABLE float8_atomic (n int, value float8);
INSERT INTO float8_atomic VALUES (1, '1.25');
BEGIN;
INSERT INTO float8_atomic VALUES (2, 'NaN');
ROLLBACK;
INSERT INTO float8_atomic VALUES (3, '2.5'), (4, '1e309');
SELECT * FROM float8_atomic ORDER BY n;
DROP TABLE float8_atomic;
""",
]


def protocol_cases():
    cases = []
    for value in VALUES + INVALID:
        cases.append(('SELECT $1::float8', [], [value.encode()], [], []))
    for value in [0.0, -0.0, 1.25, -2.5, float('inf'), -float('inf'), float('nan'),
                  5e-324, 1.7976931348623157e308]:
        for result in [0, 1]:
            cases.append(('SELECT $1', [701], [struct.pack('!d', value)], [1], [result]))
    for value in [b'', b'\0' * 7, b'\0' * 9]:
        cases.append(('SELECT $1', [701], [value], [1], [1]))
    # Binary I/O preserves the NaN sign and payload, unlike textual NaN input.
    for bits in [0x7ff8000000000001, 0xfff8000000000042, 0x7ff0000000000001]:
        cases.append(('SELECT $1', [701], [struct.pack('!Q', bits)], [1], [1]))
    cases.append(('SELECT $1', [701], [None], [1], [1]))
    for sql, values in [
        ('SELECT $1::double precision', [b'1.25']),
        ('SELECT float8in($1)', [b'1.25']),
        ("SELECT pg_input_is_valid($1, 'float8')", [b'1e309']),
        ("SELECT COALESCE($1, '1.25'::float8)", [None]),
        ("SELECT NULLIF($1::int, $2::float8)", [b'1', b'2.5']),
        ('SELECT NULLIF($1::float8, $2::int)', [b'2.5', b'1']),
        ('SELECT $1::float8 = $2', [b'1.25', b'1.25']),
        ('SELECT $1::float8 IN ($2, 2)', [b'1.25', b'1.25']),
        ('SELECT GREATEST($1::int8, $2::float8)', [b'2', b'1.25']),
        ('SELECT CASE WHEN true THEN $1::int2 ELSE $2::float8 END', [b'2', b'1.25']),
    ]:
        cases.append((sql, [], values, [], []))
    for typ in ['int2', 'int4', 'int8']:
        for value in ['2.5', '3.5', '-2.5', '-3.5']:
            cases.append((f'SELECT $1::float8::{typ}', [], [value.encode()], [], [1]))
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


def observe_prepared_settings(port, parameter_cast=False):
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

        query('SET extra_float_digits = 1')
        if parameter_cast:
            sql = 'SELECT $1::float8::text, $1::float8'
        else:
            query('CREATE TABLE float8_settings (value float8)')
            query("INSERT INTO float8_settings VALUES ('1.2345678901234567')")
            sql = 'SELECT value::text, $1::float8 FROM float8_settings'
        step(wire.parse(sql, name=b'float8_digits') + packet(b'S'), {'Z'})
        query('BEGIN')
        value = b'1.2345678901234567'
        step(wire.bind([value], statement=b'float8_digits', portal=b'pending') + packet(b'H'), {'2'})
        query('SET LOCAL extra_float_digits = -5')
        step(wire.execute(portal=b'pending') + packet(b'S'), {'Z'})
        query('ROLLBACK')
        step(wire.bind([value], statement=b'float8_digits') + wire.execute() + packet(b'S'), {'Z'})
        if not parameter_cast:
            query('DROP TABLE float8_settings')
        return records
    finally:
        client.close()


def check_protocol(reference_port, squeal_port):
    cases = protocol_cases()
    for case in cases:
        expected, actual = observe(reference_port, *case), observe(squeal_port, *case)
        assert expected == actual, ('float8 protocol', case, expected, actual)
    print(f'{len(cases)} float8 protocol conversations matched metadata, values and error phases/codes.')
    expected, actual = observe_prepared_settings(reference_port), observe_prepared_settings(squeal_port)
    assert expected == actual, ('float8 prepared extra_float_digits', expected, actual)
    print('1 named float8 extra_float_digits execution/rollback conversation matched exactly.')
    if reference_port != squeal_port:
        for typ in ['int2', 'int4', 'int8']:
            for value in ['NaN', 'Infinity']:
                case = (f'SELECT $1::float8::{typ}', [], [value.encode()], [], [1])
                expected, actual = observe(reference_port, *case), observe(squeal_port, *case)
                assert [tag for tag, _ in expected] == ['1', 't', 'T', 'E', 'Z'], expected
                assert [tag for tag, _ in actual] == ['1', 't', 'T', '2', 'T', 'E', 'Z'], actual
                assert expected[:3] == actual[:3]
                assert expected[-2:] == actual[-2:] == [('E', '22003'), ('Z', '49')]
        print('6 known planner-phase gaps, no parity credit: constant float-to-integer failures at PostgreSQL Bind / Squeal Execute.')
        expected = observe_prepared_settings(reference_port, parameter_cast=True)
        actual = observe_prepared_settings(squeal_port, parameter_cast=True)
        def rows(records):
            return [wire.row_values(bytes.fromhex(body)) for events in records
                    for tag, body in events if tag == 'D']
        assert rows(expected) == [[b'1.2345678901234567', b'1.23456789'],
                                  [b'1.2345678901234567', b'1.2345678901234567']]
        assert rows(actual) == [[b'1.23456789', b'1.23456789'],
                                [b'1.2345678901234567', b'1.2345678901234567']]
        assert expected[:5] == actual[:5] and expected[6:] == actual[6:]
        print('1 known planner-value gap, no parity credit: parameter float-to-text cast folds at PostgreSQL Bind; Squeal evaluates at Execute after a setting change.')


def check_formatting(reference_port, squeal_port):
    rng = random.Random(701)
    boundary = [((exponent << 52) | fraction) for exponent in range(2048)
                for fraction in [0, 1, (1 << 51), (1 << 52) - 1]]
    shortest = boundary + [rng.getrandbits(64) for _ in range(10000)]
    legacy = shortest[:32] + [rng.getrandbits(64) for _ in range(512)]
    clients = [Client(reference_port), Client(squeal_port)]
    count = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for digits in [1, *range(-15, 1)]:
            for client in clients:
                client.sock.sendall(packet(b'Q', f'SET extra_float_digits = {digits}\0'.encode()))
                messages = wire.until_ready(client.sock)
                assert not any(tag == b'E' for tag, _ in messages), messages
                client.sock.sendall(wire.parse('SELECT $1, $1::text', [701]) + packet(b'S'))
                messages = wire.until_ready(client.sock)
                assert not any(tag == b'E' for tag, _ in messages), messages
            for bits in shortest if digits > 0 else legacy:
                replies = []
                request = wire.bind([struct.pack('!Q', bits)], [1]) + wire.execute() + packet(b'S')
                for client in clients:
                    client.sock.sendall(request)
                    replies.append(wire.until_ready(client.sock))
                assert not any(tag == b'E' for tag, _ in replies[0]), (digits, bits, replies)
                assert replies[0] == replies[1], (digits, hex(bits), replies)
                count += 1
    finally:
        for client in clients:
            client.close()
    print(f'{count} float8 formatter samples matched PostgreSQL row output and text casts exactly.')
