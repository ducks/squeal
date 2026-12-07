"""PostgreSQL JSONB canonicalization, comparison and protocol checks."""
import random
import socket

from extended_protocol_reference import Client
import copy_cases


def literal(value):
    return "'" + value.replace("'", "''") + "'"


VALUES = [
    'null', 'true', 'false', '[]', '{}', '""', '"é雪"',
    ' { "b": 1, "a": 2, "b": 3 } ',
    '{"bbb":1,"aa":2,"z":3,"a":4,"bb":5}',
    '{"é":1,"zz":2,"雪":3,"abc":4,"a":5}',
    '{"a":1,"\\u0061":2,"a":3}',
    '{"a":{"b":1,"b":2},"a":[3,{"x":1,"x":4}]}',
    r'"\u00e9\u96ea"', r'"\ud83d\ude00"',
    r'"\"\\\/\b\f\n\r\t"',
    '0', '-0', '-0.00', '1.000', '1e2', '1.2300e2', '1e-3',
    '12345678901234567890123456789012345678901234567890.012300',
    '-0.0000000000000000000000000000000000000000012300',
    '1e1000', '1e-1000',
    '[[],null,{},[null],[[]],true,false,"a",1.00]',
]

SORT_VALUES = ['[]', 'null', '""', '"a"', '-1', '0', '1.1', 'false', 'true',
               '[null]', '[[]]', '[1]', '[1,2]', '{}', '{"a":1}',
               '{"b":0,"a":1}', '{"a":1,"b":0}']

QUERIES = [f'SELECT {literal(value)}::jsonb AS value, {literal(value)}::jsonb::text AS text_value'
           for value in VALUES]
QUERIES += [
    "SELECT jsonb_in('{\"a\":1}'), jsonb_in(NULL), NULL::jsonb, 'null'::jsonb IS NULL",
    "SELECT '{\"b\":1,\"a\":2}'::json::jsonb, '{\"b\":1,\"a\":2}'::jsonb::json",
    "SELECT '123'::text::jsonb, '[1]'::varchar::jsonb, 'true'::name::jsonb",
    "SELECT '123'::jsonb::varchar(2), 'true'::jsonb::name",
    "SELECT COALESCE(NULL::jsonb, '{}'), NULLIF('1.0'::jsonb, '1')",
    "SELECT '1'::jsonb = '1.000'::jsonb, '-0.00'::jsonb = '0'::jsonb, '1e2'::jsonb = '100'::jsonb",
    "SELECT '{\"a\":1,\"b\":2}'::jsonb = '{\"b\":2.0,\"a\":1.00}'::jsonb",
    "SELECT '[]'::jsonb < 'null'::jsonb, '[[]]'::jsonb < '[null]'::jsonb",
    "SELECT '1'::jsonb IN ('1.0', '2'), 'null'::jsonb IN ('null'), NULL::jsonb IN ('null')",
    "SELECT GREATEST('[]'::jsonb, 'null', 'false'), LEAST('{}'::jsonb, '[1]', '1')",
    "SELECT pg_input_is_valid('[1,]', 'jsonb'), pg_input_is_valid('{\"a\":1}', 'jsonb')",
    'CREATE TABLE jsonb_values (id int, document jsonb)',
    'INSERT INTO jsonb_values VALUES ' + ', '.join(f'({index}, {literal(value)})' for index, value in enumerate(SORT_VALUES)),
    'SELECT id, document FROM jsonb_values ORDER BY document, id',
    'SELECT DISTINCT document FROM jsonb_values ORDER BY document',
    "SELECT id FROM jsonb_values WHERE document > 'false'::jsonb ORDER BY id",
    'DROP TABLE jsonb_values',
]

SCRIPTS = [
    'CREATE TABLE jsonb_assignment (document jsonb);\n'
    'CREATE TABLE json_assignment (document json);\n'
    'INSERT INTO jsonb_assignment VALUES (\'{"a":1,"a":2}\'::json);\n'
    'INSERT INTO json_assignment VALUES (\'{"a":1,"a":2}\'::jsonb);\n'
    'SELECT * FROM jsonb_assignment;\nSELECT * FROM json_assignment;\n'
    'DROP TABLE jsonb_assignment;\nDROP TABLE json_assignment;\n',
    "\\t off\nSELECT '{}'::jsonb, jsonb_in('{}'), NULL::jsonb;\n",
    'CREATE TABLE jsonb_copy (id int, document jsonb);\n'
    'COPY public.jsonb_copy FROM stdin;\n'
    '1\t{"bb":1,"a":2,"bb":3}\n2\tnull\n3\t\\N\n'
    '4\t[1.2300e2,{"z":0,"a":"é"}]\n\\.\n'
    'SELECT * FROM jsonb_copy ORDER BY id;\nDROP TABLE jsonb_copy;\n'
]

INVALID = ['', 'NaN', '[1,]', '{"a":}', r'"\u0000"', r'"\ud800"',
           r'"\udc00"', r'"\ud800\u0041"', r'"\ud800\ud800"',
           '1e131072', '1e-16384']


def _conversation(client, sql, values, formats, results):
    client.events.clear()
    for step in [lambda: client.parse(sql, [3802] * len(values)),
                 lambda: client.describe('S'), lambda: client.bind(values, formats, results),
                 lambda: client.describe('P'), lambda: client.execute()]:
        result = step()
        assert copy_cases.error_code(result) is None, (sql, values, result)
    client.sync()
    return [(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend']


def _query(client, sql):
    client.send('Q', sql.encode() + b'\0')
    result = client.read_until({'Z'})
    assert copy_cases.error_code(result) is None, (sql, result)
    return [(e['tag'], e['body_hex']) for e in result]


def _documents():
    rng = random.Random(1873802)
    keys = ['a', 'b', 'aa', 'é', 'zz', '雪', 'abc']

    def value(depth):
        kind = rng.randrange(5 if depth else 3)
        if kind == 0:
            return rng.choice(['null', 'true', 'false', '""', '"é雪"', r'"\ud83d\ude00"'])
        if kind == 1:
            sign = rng.choice(['', '-'])
            whole = rng.randrange(10**30)
            fraction = str(rng.randrange(10**10)).zfill(10) + '0' * rng.randrange(4)
            return f'{sign}{whole}.{fraction}e{rng.randrange(-20, 21)}'
        if kind == 2:
            return rng.choice(['[]', '{}', '0', '-0.00', '1.000', '1e2'])
        if kind == 3:
            return '[' + ','.join(value(depth - 1) for _ in range(rng.randrange(4))) + ']'
        return '{' + ','.join('"' + rng.choice(keys) + '":' + value(depth - 1)
                              for _ in range(rng.randrange(5))) + '}'

    return [value(3) for _ in range(64)]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    count = 0
    documents = _documents()
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for value in [None] + VALUES + documents:
            for source in [0, 1]:
                raw = None if value is None else (b'\x01' if source else b'') + value.encode()
                for target in [0, 1]:
                    results = [_conversation(client, 'SELECT $1::jsonb AS value, $1::jsonb::text AS text_value',
                                             [raw], [source], [target]) for client in clients]
                    assert results[0] == results[1], (value, source, target, results)
                    count += 1

        pairs = [(documents[i], documents[(i * 17 + 3) % len(documents)]) for i in range(64)]
        pairs += [('1', '1.000'), ('-0.00', '0'), ('[]', 'null'), ('[[]]', '[null]'),
                  ('{"a":1,"b":2}', '{"b":2.0,"a":1.00}'),
                  ('[1,2]', '[1,2.000]'), ('{"a":1,"a":2}', '{"a":2}')]
        for left, right in pairs:
            results = [_conversation(client,
                                     'SELECT $1::jsonb = $2::jsonb, $1::jsonb < $2::jsonb, $1::jsonb > $2::jsonb',
                                     [left.encode(), right.encode()], [0], [0]) for client in clients]
            assert results[0] == results[1], (left, right, results)
            count += 1

        for client in clients:
            _query(client, 'CREATE TABLE jsonb_random_order (id int, document jsonb)')
            _query(client, 'INSERT INTO jsonb_random_order VALUES ' + ', '.join(
                f'({index}, {literal(value)})' for index, value in enumerate(documents)))
        results = [_query(client, 'SELECT id::text AS n, document::text AS value FROM jsonb_random_order ORDER BY document, id')
                   for client in clients]
        assert results[0] == results[1], results
        for client in clients:
            _query(client, 'DROP TABLE jsonb_random_order')

        errors = 0
        malformed = [(value.encode(), 0) for value in INVALID]
        malformed += [(b'\x01' + value.encode(), 1) for value in INVALID]
        malformed += [(b'', 1), (b'\x00{}', 1), (b'\x02{}', 1), (b'\xff{}', 1),
                      (b'\x01\xff', 1), (b'\xff', 0)]
        for raw, source in malformed:
            codes = []
            for client in clients:
                result = client.parse('SELECT $1::jsonb AS value', [3802])
                assert copy_cases.error_code(result) is None, result
                result = client.bind([raw], [source])
                codes.append(copy_cases.error_code(result))
                client.sync()
            assert codes[0] is not None and codes[0] == codes[1], (raw, source, codes)
            errors += 1
    finally:
        for client in clients:
            client.close()
    print(f'{count} JSONB protocol conversations matched exact metadata, canonical values and comparisons; 64 randomized documents matched stored ordering; {errors} malformed-input SQLSTATE cases checked separately from full diagnostics.')
