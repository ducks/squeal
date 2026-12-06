"""JSON preservation and grammar checks against pinned PostgreSQL."""
import json
import random
import socket
from extended_protocol_reference import Client
import copy_cases

VALUES = ['null', 'true', 'false', '0', '-0', '123456789012345678901234567890',
          '1e99999999999999999999', '-1.23000e-1000000', '""', '"é雪"',
          r'"\u0000"', r'"\ud800"', r'"\udc00"', r'"\ud800\udc00"',
          ' { "b": 1, "a": 2, "b": 3 } ', '[]', '{}', '[[],{},true,false,null]',
          ' "a\\nb\\t\\r\\b\\f\\/\\\\\\\"" ', '\n [ 1,\n2 ]\t']
INVALID = ['', ' ', 'Null', 'NaN', 'Infinity', '+1', '01', '-01', '1.', '1e', '1e+',
           '1e1x', '1é', '雪', '-' , '[', '{', '[1,]', '[,]', '{1:2}', '{"a" 2}', '{"a":}',
           '{"a":1,}', '[1 2]', '{}[]', 'null false', '"unterminated', '"a\n"',
           r'"\x"', r'"\雪"', r'"\u雪000"', r'"\u000x"', r'"\u00', '"\\']

def literal(text):
    return "'" + text.replace("'", "''") + "'"

QUERIES = [f'SELECT {literal(v)}::json, {literal(v)}::json::text' for v in VALUES]
QUERIES += [f"SELECT * FROM pg_input_error_info({literal(v)}, 'json')" for v in INVALID]
QUERIES += [
    "SELECT json_in('true'), json_in(NULL), NULL::json, 'null'::json IS NULL",
    "SELECT 'true'::json::varchar(2), 'false'::json::name, 'false'::name::json",
    "SELECT COALESCE(NULL::json, '[1]'), CASE WHEN false THEN 'true'::json ELSE 'null'::json END",
    "SELECT pg_input_is_valid('[1,]', 'json'), pg_input_is_valid('[1]', 'json')",
    'CREATE TABLE json_values (id int, value json)',
    '''INSERT INTO json_values VALUES (1, ' {"a":1,"a":2} '), (2, NULL), (3, 'null')''',
    'SELECT * FROM json_values ORDER BY id',
    'DROP TABLE json_values',
]
SCRIPTS = [
    'CREATE TABLE json_copy (id int, value json);\nCOPY public.json_copy FROM stdin;\n'
    '1\t {"a":1,"a":2} \n2\tnull\n3\t\\N\n4\t"\\\\u0000"\n\\.\n'
    'SELECT * FROM json_copy ORDER BY id;\nDROP TABLE json_copy;\n'
]

def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    rng = random.Random(114)
    values = VALUES + [json.dumps({'n': rng.randrange(-10**60, 10**60), 'v': [rng.random(), None, '雪']}) for _ in range(32)]
    count = 0
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        for value in [None] + [v.encode() for v in values]:
            for source in [0, 1]:
                for target in [0, 1]:
                    results = []
                    for client in clients:
                        client.events.clear()
                        for step in [lambda: client.parse('SELECT $1::json, $1::json::text', [114]),
                                     lambda: client.describe('S'), lambda: client.bind([value], [source], [target]),
                                     lambda: client.describe('P'), lambda: client.execute()]:
                            reply = step()
                            assert reply[-1]['tag'] != 'E', (value, reply)
                        client.sync()
                        results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
                    assert results[0] == results[1], (value, source, target, results)
                    count += 1
        for value in INVALID:
            for source in [0, 1]:
                for client in clients:
                    client.parse('SELECT $1::json', [114])
                    result = client.bind([value.encode()], [source])
                    assert copy_cases.error_code(result) == '22P02', (value, result)
                    client.sync()
        for raw in [b'\xff', b'"\xc3("']:
            for source in [0, 1]:
                for client in clients:
                    client.parse('SELECT $1::json', [114])
                    result = client.bind([raw], [source])
                    assert copy_cases.error_code(result) == '22021', (raw, result)
                    client.sync()
        samples = []
        for _ in range(256):
            original = rng.choice(VALUES)
            position = rng.randrange(len(original) + 1)
            replacement = rng.choice(['', '"', '\\', ':', ',', ']', '{', '0', 'e', '雪', '\n', 'null'])
            samples.append(original[:position] + replacement + original[min(position + 1, len(original)):])
        for sample in samples:
            results = []
            for client in clients:
                client.events.clear()
                client.parse("SELECT pg_input_is_valid($1::text, 'json')", [25])
                client.bind([sample.encode()])
                reply = client.execute()
                assert reply[-1]['tag'] != 'E', (sample, reply)
                client.sync()
                results.append([(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend'])
            assert results[0] == results[1], (sample, results)
        for sql in ["SELECT '{}'::json = '{}'::json", "SELECT '{}'::json IN ('{}')",
                    "SELECT NULLIF('{}'::json, '{}')", "SELECT GREATEST('{}'::json)",
                    "SELECT '{}'::json ORDER BY 1", "SELECT DISTINCT '{}'::json",
                    'SELECT $1, $1::json ORDER BY 1', 'SELECT DISTINCT $1, $1::json']:
            for client in clients:
                result = client.parse(sql)
                # GREATEST rejects during planning on PostgreSQL rather than Parse.
                if copy_cases.error_code(result) is None:
                    result = client.bind([])
                expected_code = '42P08' if '$1' in sql else '42883'
                assert copy_cases.error_code(result) == expected_code, (sql, result)
                client.sync()
    finally:
        for client in clients:
            client.close()
    print(f'{count} JSON conversations matched metadata and preserved text/binary values exactly; 256 mutated-input validation conversations matched; {len(INVALID)*2} invalid inputs, 4 invalid-UTF8, 6 missing-operator and 2 parameter-inference SQLSTATE cases checked (not full diagnostic parity).')
