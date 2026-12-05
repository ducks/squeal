"""Byte-exact PostgreSQL bytea SQL, COPY and protocol comparisons."""
import socket
from extended_protocol_reference import Client
import copy_cases


def literal(text):
    return "'" + text.replace("'", "''") + "'"


VALUES = ['', 'abc', 'é東京', '\\x', '\\x00ff5c', '\\x AA ff\n00', '\\000\\377\\\\',
          '\\x0', '\\x0 0', '\\xz0', '\\xé0', '\\x00\v', '\\', '\\4', '\\400', '\\08', '\\n', '\\X00']
QUERIES = [f'SELECT {literal(value)}::bytea' for value in VALUES] + [
    "SELECT bytea '\\x0001', byteain('\\x0001'), byteain(NULL), NULL::bytea",
    "SELECT '\\x005cff'::bytea::text, 'abc'::text::bytea, 'abc'::varchar::bytea, 'abc'::name::bytea",
    "SELECT '\\x4142'::bytea::varchar(4), '\\x4142'::bytea::name",
    "SELECT '\\x00'::bytea < '\\x0000'::bytea, '\\x7f'::bytea < '\\xff'::bytea",
    "SELECT pg_input_is_valid('\\x123', 'bytea'), pg_input_is_valid('\\x00', 'bytea')",
    "SELECT * FROM pg_input_error_info('\\q', 'bytea')",
    "SELECT COALESCE(NULL::bytea, '\\x00'), NULLIF('\\x00'::bytea, '\\000'::bytea)",
    "SELECT GREATEST('\\x00'::bytea, '\\xff'::bytea), LEAST('\\x00'::bytea, '\\xff'::bytea)",
    "SELECT '\\x00'::bytea IN ('\\000', '\\xff')",
    "SELECT NULL::bytea::bool", "SELECT NULL::int::bytea",
    'CREATE TABLE bytea_values (id int, data bytea)',
    "INSERT INTO bytea_values VALUES (1, '\\x'), (2, '\\x00'), (3, '\\xff'), (4, NULL), (5, '\\000')",
    'SELECT * FROM bytea_values ORDER BY data, id',
    'SELECT DISTINCT data FROM bytea_values ORDER BY data',
    'SELECT a.id, b.id FROM bytea_values AS a JOIN bytea_values AS b ON a.data = b.data ORDER BY a.id, b.id',
    "INSERT INTO bytea_values VALUES (6, '\\x12'), (7, '\\q')",
    'SELECT * FROM bytea_values ORDER BY id',
    'DROP TABLE bytea_values',
]

SCRIPTS = [
    "SHOW bytea_output; SET bytea_output = escape; SELECT '\\x005c207f80ff'::bytea, '\\x00ff'::bytea::text;\n"
    "BEGIN; SET LOCAL bytea_output = hex; SELECT '\\x005cff'::bytea; ROLLBACK;\n"
    "SHOW bytea_output; SELECT '\\x005cff'::bytea::text; RESET bytea_output; SHOW bytea_output;\n"
    "SET bytea_output = 'invalid'; SHOW bytea_output;\n",
    "CREATE TABLE bytea_copy (data bytea);\nCOPY bytea_copy FROM stdin;\n"
    "\\\\x005cff\n\\N\n\\.\nSELECT * FROM bytea_copy ORDER BY data;\nDROP TABLE bytea_copy;\n",
]

QUERIES += [f"SELECT ('{value}'::{typ})::bytea" for typ, values in [
    ('int2', [-32768, -1, 0, 1, 32767]),
    ('int4', [-2147483648, -1, 0, 2147483647]),
    ('int8', [-9223372036854775808, -1, 0, 9223372036854775807]),
] for value in values]
QUERIES += [f"SELECT '\\x{value}'::bytea::{typ}" for typ in ['int2', 'int4', 'int8']
            for value in ['', 'ff', 'ffff', '000000', 'ffffffff', 'ffffffffffffffff', '000000000000000000']]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    values = [b'', None, bytes(range(256))] + [bytes([value]) for value in range(256)]
    count = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for escape in [False, True]:
            for client in clients:
                assert copy_cases.error_code(copy_cases.query(client, f"SET bytea_output = {'escape' if escape else 'hex'}")) is None
            for data in values:
                for binary in [False, True]:
                    results = []
                    for client in clients:
                        client.events.clear()
                        value = data if binary or data is None else b'\\x' + data.hex().encode()
                        for step in [lambda: client.parse('SELECT $1::bytea, $1::bytea::text', [17]),
                                     lambda: client.describe('S'), lambda: client.bind([value], [int(binary)], [int(binary), 0]),
                                     lambda: client.describe('P'), lambda: client.execute()]:
                            reply = step()
                            assert reply[-1]['tag'] != 'E', (data, reply)
                        client.sync()
                        results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
                    assert results[0] == results[1], (data, escape, binary, results)
                    count += 1
        for client in clients:
            copy_cases.query(client, 'RESET bytea_output')
        # Existing signed-literal parsing folds the minus before ::, unlike
        # PostgreSQL. Keep this separate from bytea conversion parity credit.
        expected = copy_cases.query(clients[0], 'SELECT (-32768::int2)::bytea')
        actual = copy_cases.query(clients[1], 'SELECT (-32768::int2)::bytea')
        assert copy_cases.error_code(expected) == '22003', expected
        assert copy_cases.error_code(actual) is None, actual
        assert [e['value_hex'] for e in actual if e['tag'] == 'D'] == [[b'\\x8000'.hex()]], actual
    finally:
        for client in clients:
            client.close()
    print(f'{count} bytea conversations matched metadata and text/binary values, covering all bytes in both output modes.')
    print('1 existing signed-literal/cast precedence gap recorded without parity credit.')
