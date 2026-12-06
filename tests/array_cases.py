"""Independent PostgreSQL comparisons for bounded typed array values."""
import ipaddress
import socket
import struct

from extended_protocol_reference import Client
import copy_cases


def literal(value):
    return "'" + value.replace("'", "''") + "'"


def text_array(values):
    def element(value):
        if value is None:
            return 'NULL'
        return '"' + str(value).replace('\\', '\\\\').replace('"', '\\"') + '"'
    return '{' + ','.join(element(value) for value in values) + '}'


def binary_array(element_oid, dimensions, values, flags=None):
    if flags is None:
        flags = int(any(value is None for value in values))
    result = struct.pack('!iii', len(dimensions), flags, element_oid)
    result += b''.join(struct.pack('!ii', length, lower) for length, lower in dimensions)
    for value in values:
        result += struct.pack('!i', -1 if value is None else len(value))
        if value is not None:
            result += value
    return result


VALUES = [
    ('int[]', '{}'),
    ('int[]', '{1,NULL,-2147483648,2147483647}'),
    ('int[]', '{{1,2},{3,4}}'),
    ('int[]', '{{{{{{1}}}}}}'),
    ('int[]', '[-2:-1][3:4]={{1,2},{3,4}}'),
    ('bigint[]', '{-9223372036854775808,9223372036854775807,NULL}'),
    ('text[]', text_array(['', 'NULL', None, 'a,b', 'a{b}', 'x\\y', 'a"b', 'é雪'])),
    ('text[]', '{NULL,NuLl,"NULL","null",n\\ull}'),
    ('text[]', '{  a b  ,"  a b  ",a\\ b}'),
    ('text[]', '[0:1]={left,right}'),
    ('varchar[]', text_array(['', None, 'é雪', 'abcd'])),
    ('inet[]', '{127.0.0.1,10.255.255.255/8,::1,NULL,2001:DB8::1/64}'),
]

QUERIES = [f'SELECT {literal(value)}::{ty} AS value, {literal(value)}::{ty}::text AS text_value'
           for ty, value in VALUES]
QUERIES += [
    "SELECT array_in('{x,NULL}', 1043, 2147483647), array_in('{\"\"}', 1043, 4)",
    "SELECT '{1}'::int[], '{}'::varchar(2)[], '{{a,b}}'::text[][]",
    "SELECT array_in('{1,NULL,2}', 23, -1) AS value, array_in(NULL, 23, -1) AS missing",
    "SELECT NULL::anyarray, array_in(NULL, 0, -1), anyarray_in(NULL)",
    "SELECT '{}'::int[] IS NULL, NULL::int[] IS NULL, '{NULL}'::text[] IS NULL",
    "SELECT '{1,NULL,-2}'::int[]::bigint[], '{1,NULL,-2}'::bigint[]::int[]",
    "SELECT '{1,NULL,-2}'::int[]::text[], '{1,NULL,-2}'::text[]::int[]",
    "SELECT '{abcd,é雪x,x  }'::varchar(2)[], '{abcd,é雪x,x  }'::text[]::varchar(2)[]",
    "SELECT COALESCE(NULL::int[], '{1}'), NULLIF('{1}'::int[], '{1}')",
    "SELECT COALESCE(NULL::int[], '{1}'::bigint[])",
    "SELECT GREATEST('{1,NULL}'::int[], '{1,2}'), LEAST('{}'::int[], '{1}')",
    "SELECT '{1}'::int[] IN ('{2}', '{1}'), '{NULL}'::int[] = '{NULL}'::int[]",
    "SELECT '{}'::int[] < '{1}'::int[], '{1,NULL}'::int[] > '{1,2}'::int[]",
    "SELECT '[0:1]={1,2}'::int[] = '{1,2}'::int[], '[0:1]={1,2}'::int[] < '{1,2}'::int[]",
    'CREATE TABLE array_values (id int, numbers int[], words varchar(2)[], addresses inet[])',
    "INSERT INTO array_values VALUES (1, '{1,NULL,2}', '{ab,é雪}', '{127.0.0.1,::1}'), (2, '{}', '{}', '{}'), (3, NULL, NULL, NULL)",
    "INSERT INTO array_values VALUES (4, '[0:1]={1,2}', '{abcd}'::varchar(2)[], NULL)",
    'SELECT * FROM array_values ORDER BY id',
    'SELECT numbers FROM array_values ORDER BY numbers, id',
    'SELECT DISTINCT numbers FROM array_values ORDER BY numbers',
    'DROP TABLE array_values',
]

SCRIPTS = [
    "\\t off\nSELECT '{1}'::int[], '{}'::varchar(2)[], '{2}'::_int4;\n",
    'CREATE TABLE array_copy (id int, numbers int[], words text[]);\n'
    'COPY public.array_copy FROM stdin;\n'
    '1\t[0:1]={1,2}\t{"NULL",NULL,"a,b"}\n'
    '2\t{}\t{}\n3\t\\N\t\\N\n'
    '4\t{NULL,-1}\t{"é雪","x\\\\\\\\y"}\n\\.\n'
    'SELECT * FROM array_copy ORDER BY id;\nDROP TABLE array_copy;\n'
]


def _inet(value):
    address = ipaddress.ip_interface(value)
    raw = address.ip.packed
    return bytes([2 if len(raw) == 4 else 3, address.network.prefixlen, 0, len(raw)]) + raw


def _conversation(client, sql, oid, value, source, target):
    client.events.clear()
    for step in [lambda: client.parse(sql, [oid]), lambda: client.describe('S'),
                 lambda: client.bind([value], [source], [target]),
                 lambda: client.describe('P'), lambda: client.execute()]:
        result = step()
        assert result[-1]['tag'] != 'E', (sql, value, result)
    client.sync()
    return [(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend']


def _query(client, sql):
    client.send('Q', sql.encode() + b'\0')
    result = client.read_until({'Z'})
    assert copy_cases.error_code(result) is None, (sql, result)
    return result


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    integer = lambda value: struct.pack('!i', value)
    long_integer = lambda value: struct.pack('!q', value)
    text_values = ['', 'NULL', None, 'a,b', 'x\\y', 'a"b', 'é雪']
    cases = [
        ('int[]', 1007, 23, '{1,NULL,-2}', [(3, 1)], [integer(1), None, integer(-2)]),
        ('int[]', 1007, 23, '[-2:-1][3:4]={{1,2},{3,4}}', [(2, -2), (2, 3)], [integer(v) for v in [1, 2, 3, 4]]),
        ('bigint[]', 1016, 20, '{-9223372036854775808,NULL,9223372036854775807}', [(3, 1)], [long_integer(-2**63), None, long_integer(2**63-1)]),
        ('text[]', 1009, 25, text_array(text_values), [(len(text_values), 1)], [None if v is None else v.encode() for v in text_values]),
        ('varchar[]', 1015, 1043, text_array(text_values), [(len(text_values), 1)], [None if v is None else v.encode() for v in text_values]),
        ('inet[]', 1041, 869, '{10.255.255.255/8,::1,NULL,2001:db8::1/64}', [(4, 1)], [_inet('10.255.255.255/8'), _inet('::1/128'), None, _inet('2001:db8::1/64')]),
    ]
    cases += [(ty, oid, elem, '{}', [], []) for ty, oid, elem in
              [('int[]', 1007, 23), ('bigint[]', 1016, 20), ('text[]', 1009, 25), ('varchar[]', 1015, 1043), ('inet[]', 1041, 869)]]
    count = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for ty, oid, elem, text, dimensions, values in cases:
            sql = f'SELECT $1::{ty} AS value, $1::{ty}::text AS text_value'
            for source, raw in [(0, text.encode()), (1, binary_array(elem, dimensions, values))]:
                for target in [0, 1]:
                    expected, actual = [_conversation(client, sql, oid, raw, source, target) for client in clients]
                    assert actual == expected, (ty, source, target, text, expected, actual)
                    count += 1
        for ty, oid in [('int[]', 1007), ('bigint[]', 1016), ('text[]', 1009), ('varchar[]', 1015), ('inet[]', 1041)]:
            for target in [0, 1]:
                expected, actual = [_conversation(client, f'SELECT $1::{ty} AS value', oid, None, 1, target) for client in clients]
                assert actual == expected, (ty, expected, actual)
                count += 1
        for target in [0, 1]:
            expected, actual = [_conversation(client, 'SELECT $1::varchar(2)[]', 1015,
                                             '{abcd,é雪x}'.encode(), 0, target)
                                for client in clients]
            assert actual == expected, (target, expected, actual)
            count += 1
        for target in [0, 1]:
            results = []
            for client in clients:
                client.events.clear()
                for step in [lambda: client.parse("SELECT array_in('{1,NULL,2}',23,-1) AS value"),
                             lambda: client.describe('S'), lambda: client.bind([], [], [target]),
                             lambda: client.describe('P'), lambda: client.execute()]:
                    result = step()
                    assert copy_cases.error_code(result) is None, result
                client.sync()
                results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
            assert results[0] == results[1], (target, results)
            count += 1

        invalid_text = ['{', '{1,}', '{,1}', '{{1},{2,3}}', '[0:2]={1,2}', '{"unterminated}', '{1} trailing']
        errors = 0
        for raw in invalid_text:
            for client in clients:
                client.parse('SELECT $1::int[] AS value', [1007])
                result = client.bind([raw.encode()])
                assert copy_cases.error_code(result) == '22P02', (raw, result)
                client.sync()
            errors += 1

        for sql, code in [
                ("SELECT '{1}'::int[] = '{1}'::bigint[]", '42883'),
                ("SELECT array_in('{1}',23,-1)::int[]", '42846'),
                ("SELECT array_in(NULL,23,-1)::int[]", '42846')]:
            for client in clients:
                client.send('Q', sql.encode() + b'\0')
                result = client.read_until({'Z'})
                assert copy_cases.error_code(result) == code, (sql, result)
            errors += 1

        invalid_binary = [
            ('short header', b'\0' * 8),
            ('negative dimensions', struct.pack('!iii', -1, 0, 23)),
            ('invalid flags', struct.pack('!iii', 0, 2, 23)),
            ('wrong element oid', binary_array(25, [(1, 1)], [b'1'])),
            ('missing element', struct.pack('!iiiii', 1, 0, 23, 1, 1)),
            ('invalid element length', struct.pack('!iiiiii', 1, 0, 23, 1, 1, -2)),
            ('truncated element', struct.pack('!iiiiii', 1, 0, 23, 1, 1, 4) + b'\0'),
            ('trailing bytes', binary_array(23, [], []) + b'x'),
        ]
        for label, raw in invalid_binary:
            codes = []
            for client in clients:
                client.parse('SELECT $1::int[] AS value', [1007])
                result = client.bind([raw], [1])
                codes.append(copy_cases.error_code(result))
                client.sync()
            assert codes[0] is not None and codes[0] == codes[1], (label, codes)
            errors += 1

        for client in clients:
            _query(client, 'CREATE TABLE array_atomic (id int, value varchar(2)[])')
            _query(client, "INSERT INTO array_atomic VALUES (1, '{ab}')")
            client.parse('INSERT INTO array_atomic VALUES (2, $1), (3, $2)', [1015, 1015])
            result = client.bind([b'{cd}', b'{too_long}'])
            if copy_cases.error_code(result) is None:
                result = client.execute()
            assert copy_cases.error_code(result) == '22001', result
            client.sync()
        results = [_query(client, 'SELECT id, value FROM array_atomic ORDER BY id') for client in clients]
        rows = [[e['value_hex'] for e in result if e['tag'] == 'D'] for result in results]
        assert rows[0] == rows[1] == [['31', '7b61627d']], rows
        for client in clients:
            _query(client, 'DROP TABLE array_atomic')
    finally:
        for client in clients:
            client.close()
    print(f'{count} array protocol conversations matched exact metadata and text/binary values; {errors} input/type SQLSTATE cases and atomic typmod assignment checked separately from full diagnostics.')
