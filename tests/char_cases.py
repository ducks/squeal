"""PostgreSQL internal byte char, distinct from SQL CHAR(n)."""
from extended_protocol_reference import Client
import socket

QUERIES = [f'''SELECT '{value}'::"char", '{value}'::text::"char", '{value}'::"char"::int'''
           for value in ['', 'a', 'abc', 'é', '東京', r'\000', r'\177', r'\200',
                         r'\377', r'\777', r'\400', r'\12', r'\888', r'\1234']] + [
    '''SELECT (-128)::"char", 127::"char", 0::"char" IS NULL, NULL::"char" IS NULL''',
    '''SELECT 128::"char"''',
    '''SELECT (-129)::"char"''',
    '''SELECT 'é'::"char"::text, 'é'::"char"::name, 'abc'::name::"char"''',
    '''SELECT (-1)::"char" > 127::"char", (-128)::"char" < (-1)::"char"''',
    '''SELECT 'a'::"char" = 'abc', 'a'::"char" = 'abc'::text''',
    '''SELECT 'a'::"char" = 'a'::name, 'a'::name = 'a'::"char"''',
    '''SELECT NULLIF('a'::"char", 'b'::text), NULLIF('abc'::text, 'a'::"char")''',
    '''SELECT COALESCE(NULL::"char", 'abc'), GREATEST('a'::"char", 'b'::"char")''',
    '''SELECT COALESCE(NULL::"char", 'abc'::text)''',
    '''SELECT 'a'::"char" IN ('abc', 'b'), 'a'::"char" IN ('abc'::text, 'b'::text)''',
    '''SELECT CASE WHEN true THEN 'a'::"char" ELSE 'b' END''',
    '''SELECT pg_input_is_valid('é', '"char"')''',
    '''CREATE TABLE byte_values (value "char")''',
    '''INSERT INTO byte_values VALUES ('a'), ('abc'::text), (''), ('é'), (NULL), ((-1)::"char")''',
    '''SELECT value, value::int FROM byte_values ORDER BY value''',
    '''SELECT DISTINCT value FROM byte_values ORDER BY value''',
    '''SELECT value::int, value IS NULL FROM byte_values ORDER BY value''',
    '''SELECT value::int, value IS NULL FROM byte_values ORDER BY byte_values.value''',
    '''SELECT a.value, b.value FROM byte_values AS a LEFT JOIN byte_values AS b ON a.value = b.value ORDER BY 1, 2''',
    '''DROP TABLE byte_values''',
]
SCRIPTS = ['\\t off\n'
           '''SELECT 'a'::"char", NULLIF('a'::"char", 'b'::text), NULL::"char";\n''']


def check_protocol(reference_port, squeal_port):
    cases = [('SELECT $1', [18], [bytes([value])], [1], [result])
             for value in range(256) for result in [0, 1]]
    cases += [('SELECT $1', [18], [value], [fmt], [0]) for value, fmt in [
        (None, 1), (b'', 1), (b'ab', 1), (b'', 0), ('é'.encode(), 0), (b'\xff', 0)]]
    cases += [(sql, [], values, [], []) for sql, values in [
        ('''SELECT $1 = 'a'::"char"''', [b'a']),
        ('''SELECT COALESCE($1, 'a'::"char")''', [None]),
        ('''SELECT $1 IN ('a'::"char", 'b')''', [b'abc']),
        ('''SELECT NULL::"char"::bigint''', []),
        ('''SELECT NULL::bool::"char"''', []),
        ('''SELECT NULLIF('a'::"char", 'b'::text)''', []),
        ('''SELECT NULLIF('a'::"char", 'b'::name), NULLIF('a'::name, 'b'::"char")''', []),
    ]]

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
                raise AssertionError(f'char protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    finally:
        reference.close()
        squeal.close()
    print(f'{len(cases)} internal-char protocol conversations matched, covering all 256 bytes.')
