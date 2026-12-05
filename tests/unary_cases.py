"""Numeric sign precedence, checked negation and real parameter inference."""
import socket
from extended_protocol_reference import Client

QUERIES = [f'SELECT {expression}' for expression in [
    '-32768::int2', '(-32768)::int2', '-32767::int2', '+32768::int2',
    '-(32768::int2)', '-(2147483648)', '-2147483648', '(-2147483648)::int',
    '-2147483648::int', '-9223372036854775808',
    '-(-1)', '- -1', '+ -1', '- +1', '+(1::int2)', '-(1::int2)::int8',
    "-'-32768'::int2", "-'-2147483648'::int", "-'-9223372036854775808'::bigint",
    "-'1'", "+'1'", '-NULL', '+NULL', '-NULL::int2', '+NULL::bigint',
    "-'0'::float8", "-'-0'::float8", "-'Infinity'::float8", "-'-Infinity'::float8", "-'NaN'::float8",
    '-1::text', '+1::text', '-true', '+false', "-'\\x00'::bytea",
    '-1 IN (-1, 2)', '-1::int2 < 0', '-(1::int2) = -1',
]] + [
    'CREATE TABLE unary_values (id int, n smallint, wide bigint, score float8)',
    "INSERT INTO unary_values VALUES (1, -7, '-9223372036854775807', '-0'), (2, NULL, NULL, NULL)",
    'SELECT id, -n, +n, -wide, -score FROM unary_values ORDER BY id',
    'SELECT -n FROM unary_values WHERE -n > 0 ORDER BY -n',
    "INSERT INTO unary_values VALUES (3, '-32768', 0, '1')",
    'SELECT -n FROM unary_values ORDER BY id',
    'DROP TABLE unary_values',
]


def check_protocol(reference_port, squeal_port):
    cases = [(sql, oids, value) for sql in ['SELECT -$1', 'SELECT +$1']
             for oids, value in [([21], b'-32767'), ([23], b'-2147483647'),
                                 ([20], b'-9223372036854775807'), ([701], b'-0'), ([701], None)]]
    cases += [('SELECT -$1::float8', [], b'1.25'), ('SELECT +$1', [], b'1.25'),
              ('SELECT -($1::smallint), +($1::smallint)', [], b'-7')]
    cases += [('SELECT (-2147483648), -(2147483648), -32767::int2, (-32768)::int2', [], None)]
    clients = [Client(reference_port), Client(squeal_port)]
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for sql, oids, value in cases:
            results = []
            for client in clients:
                client.events.clear()
                values = [value] if '$1' in sql else []
                for step in [lambda: client.parse(sql, oids), lambda: client.describe('S'),
                             lambda: client.bind(values), lambda: client.describe('P'), lambda: client.execute()]:
                    reply = step()
                    assert reply[-1]['tag'] != 'E', (sql, oids, reply)
                client.sync()
                results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
            assert results[0] == results[1], (sql, oids, results)
    finally:
        for client in clients:
            client.close()
    print(f'{len(cases)} unary sign protocol conversations matched inference, metadata and values exactly.')
