"""Procedure identifiers compared against real PostgreSQL for shared functions."""
import socket
import struct
from extended_protocol_reference import Client


QUERIES = [f"SELECT '{value}'::regproc" for value in [
    '-', '0', '60', '84', '6210', '6211', '4000000000', '4294967295',
    'booleq', 'BOOLNE', ' pg_input_is_valid ', 'pg_input_error_info',
    'pg_catalog.booleq', '"pg_catalog"."boolne"', ' pg_catalog . booleq ',
    '4294967296', '18446744073709551616', '08', '+60', '-1', ' 60 ',
    '0x3c', '', ' ', 'pg_catalog.', '.booleq', '"booleq', '""',
    '"BOOLNE"', 'no_such_proc', 'no_such_schema.booleq', 'public.booleq',
    'booleq(boolean,boolean)', 'boo"leq', 'a.b.c.d', 'a.b.c.d.e',
]] + [
    "SELECT '060'::regproc::oid",
    "SELECT regproc 'booleq', 'booleq'::text::regproc, 'boolne'::name::regproc",
    "SELECT 'booleq'::regproc::oid, 'boolne'::regproc::text, 'booleq'::regproc::name",
    'SELECT 60::int::regproc, 84::bigint::regproc, 6210::oid::regproc',
    'SELECT (-1)::int::regproc, (-2147483648)::int::regproc',
    'SELECT (-1)::bigint::regproc',
    'SELECT 4294967296::bigint::regproc',
    "SELECT '4294967295'::regproc::int, '4294967295'::regproc::bigint",
    "SELECT 'booleq'::regproc = 60, 60::oid = 'booleq'::regproc, 'boolne'::regproc > 60::bigint",
    "SELECT 'booleq'::regproc < 'boolne'::regproc, '4294967295'::regproc = (-1)::int",
    "SELECT 'booleq'::regproc IN (60::oid, 84), 84::oid IN ('booleq'::regproc, 'boolne'::regproc)",
    "SELECT 'booleq'::regproc NOT IN ('boolne'::regproc, NULL)",
    "SELECT 'booleq'::regproc IN ('booleq', 'boolne')",
    "SELECT 'booleq'::regproc IN ('booleq')",
    "SELECT 'booleq' IN ('booleq'::regproc, 'boolne'::regproc)",
    "SELECT COALESCE(NULL::regproc, 60::oid), COALESCE(NULL::oid, 'booleq'::regproc)",
    "SELECT COALESCE(NULL::int, 'booleq'::regproc), COALESCE(NULL::regproc, 84::bigint)",
    "SELECT NULLIF('booleq'::regproc, 84::oid), NULLIF(84::oid, 'booleq'::regproc)",
    "SELECT NULLIF('booleq'::regproc, 'boolne'::regproc)",
    "SELECT NULLIF('booleq'::regproc, 60), NULLIF(84, 'booleq'::regproc)",
    "SELECT GREATEST('booleq'::regproc, 84::oid), LEAST(84::oid, 'booleq'::regproc)",
    "SELECT CASE WHEN true THEN 'booleq'::regproc ELSE NULL::oid END",
    "SELECT pg_input_is_valid('booleq', 'regproc'), pg_input_is_valid('missing_proc', 'regproc')",
    "SELECT pg_input_is_valid('4294967296', 'regproc'), pg_input_is_valid('', 'regproc')",
    "SELECT * FROM pg_input_error_info('missing_proc', 'regproc')",
    'CREATE TABLE procedure_values (proc regproc, id oid, n int)',
    "INSERT INTO procedure_values VALUES ('boolne', 84, 84), ('booleq', 60, 60), ('booleq', 60, 60), ('4294967295', '4294967295', -1), (NULL, NULL, NULL)",
    'SELECT * FROM procedure_values ORDER BY proc',
    'SELECT DISTINCT proc FROM procedure_values ORDER BY proc',
    'SELECT proc = id, proc = n, COALESCE(proc, id), NULLIF(proc, id) FROM procedure_values ORDER BY proc',
    'SELECT a.proc, b.proc FROM procedure_values AS a LEFT JOIN procedure_values AS b ON a.proc = b.id ORDER BY 1, 2',
    'INSERT INTO procedure_values (proc) VALUES (60::oid), (84::int), (6210::bigint)',
    "INSERT INTO procedure_values (id, n) VALUES ('booleq'::regproc, '4294967295'::regproc)",
    'SELECT * FROM procedure_values ORDER BY proc, id, n',
    'DROP TABLE procedure_values',
]

SCRIPTS = [
    '\\t off\n'
    "SELECT 'booleq'::regproc, COALESCE(NULL::regproc, 84::oid), NULLIF('booleq'::regproc, 84::oid);\n",
    '''CREATE TABLE procedure_tx (proc regproc);
BEGIN;
INSERT INTO procedure_tx VALUES ('booleq');
INSERT INTO procedure_tx VALUES (-1::bigint);
COMMIT;
SELECT * FROM procedure_tx;
INSERT INTO procedure_tx VALUES ('boolne'), ('-'), (NULL);
SELECT proc, proc::oid FROM procedure_tx ORDER BY procedure_tx.proc;
DROP TABLE procedure_tx;
''',
]


def check_protocol(reference_port, squeal_port):
    cases = []
    for value in [0, 60, 84, 6210, 6211, 2147483648, 4294967295]:
        for binary in [0, 1]:
            for result_binary in [0, 1]:
                encoded = struct.pack('!I', value) if binary else str(value).encode()
                cases.append(('SELECT $1', [24], [encoded], [binary], [result_binary]))
    for value in [None, b'booleq', b'pg_catalog.boolne', b'pg_input_is_valid', b'-',
                  b'08', b'4294967296', b'missing_proc', b'"booleq', b'bad\0name', b'\xff',
                  b'a.b.c.d', b'a.b.c.d.e', b'"boo""leq"', b'\vbooleq\v']:
        cases.append(('SELECT $1', [24], [value], [0], [0]))
    for value in [None, b'', b'\0' * 3, b'\0' * 5]:
        cases.append(('SELECT $1', [24], [value], [1], [1]))
    for sql, value in [
        ("SELECT $1 = 'booleq'::regproc", b'60'),
        ("SELECT $1 = 'booleq'::regproc", b'booleq'),
        ("SELECT $1 IN ('booleq'::regproc, 'boolne'::regproc)", b'84'),
        ("SELECT NULLIF($1, 'booleq'::regproc)", b'84'),
        ("SELECT COALESCE($1, 'booleq'::regproc)", None),
        ("SELECT COALESCE(NULL::regproc, $1::oid)", b'60'),
        ("SELECT COALESCE(NULL::oid, $1::regproc)", b'booleq'),
        ("SELECT NULLIF($1::regproc, 84::oid)", b'booleq'),
        ("SELECT NULLIF($1::oid, 'booleq'::regproc)", b'84'),
        ("SELECT NULLIF($1::regproc, 84)", b'booleq'),
        ("SELECT GREATEST($1::regproc, 84::oid)", b'booleq'),
        ("SELECT CASE WHEN true THEN $1::regproc ELSE NULL::oid END", b'booleq'),
    ]:
        cases.append((sql, [], [value], [], []))
    for sql in [
        'SELECT NULL::bool::regproc', 'SELECT NULL::regproc::bool',
        'SELECT NULL::"char"::regproc', 'SELECT NULL::regproc::"char"',
        "SELECT COALESCE(NULL::regproc, 60::oid)",
        "SELECT COALESCE(NULL::oid, 'booleq'::regproc)",
        "SELECT COALESCE(NULL::int, 'booleq'::regproc)",
        "SELECT NULLIF('booleq'::regproc, 84::oid)",
        "SELECT NULLIF(84::oid, 'booleq'::regproc)",
        "SELECT NULLIF('booleq'::regproc, 'boolne'::regproc)",
    ]:
        cases.append((sql, [], [], [], []))
    cases.append(("SELECT $1 IN ('booleq'::regproc, $2)", [], [b'60', b'boolne'], [], []))

    def observe(client, sql, oids, values, formats, results):
        client.events.clear()
        for step in [lambda: client.parse(sql, oids), lambda: client.describe('S'),
                     lambda: client.bind(values, formats, results),
                     lambda: client.describe('P'), lambda: client.execute()]:
            if step()[-1]['tag'] == 'E':
                break
        client.sync()
        return [(e['tag'], e['fields']['C'] if e['tag'] == 'E' else e['body_hex'])
                for e in client.events if e['direction'] == 'backend']

    reference, squeal = Client(reference_port), Client(squeal_port)
    try:
        for client in [reference, squeal]:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for case in cases:
            expected, actual = observe(reference, *case), observe(squeal, *case)
            if actual != expected:
                raise AssertionError(f'regproc protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    finally:
        reference.close()
        squeal.close()
    print(f'{len(cases)} regproc protocol conversations matched metadata, values and error phases/codes.')
