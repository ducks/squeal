"""Scalar membership expressions compared with pinned PostgreSQL."""

from extended_protocol_reference import Client

QUERIES = [
    'SELECT 1 IN (1), 1 NOT IN (1), 1 IN (2), 1 NOT IN (2)',
    'SELECT NULL IN (1, 2), NULL NOT IN (1, 2)',
    'SELECT 1 IN (NULL, 1), 1 NOT IN (NULL, 1)',
    'SELECT 1 IN (2, NULL), 1 NOT IN (2, NULL)',
    'SELECT NULL IN (NULL, NULL), NULL NOT IN (NULL, NULL)',
    'SELECT 1 IN (1, 1, 2), 1 NOT IN (2, 2, 3)',
    "SELECT 'x' IN ('x', 'y'), 'x' NOT IN ('y', NULL)",
    "SELECT '1' IN (1, 2), 1 IN ('1', '2')",
    "SELECT NULL IN (NULL, 1), NULL IN (NULL, true)",
    'SELECT 1::int IN (2::bigint, 1), 2147483648 IN (1, 2147483648)',
    'SELECT true IN (false, true), false NOT IN (true, NULL)',
    'SELECT NOT 1 IN (1, 2), NOT 1 NOT IN (1, 2)',
    'SELECT 1 IN (1, 2) IS TRUE, 1 NOT IN (2, NULL) IS UNKNOWN',
    'SELECT true = 1 IN (1, 2), false OR 1 IN (1, 2) AND true',
    'SELECT CASE WHEN 2 IN (1, 2) THEN 7 ELSE 8 END',
    'SELECT COALESCE(1 IN (2, NULL), false)',
    'SELECT (1 IN (1)) IN (true, false)',
    "SELECT '1' IN (1, true), '1' NOT IN (2, false)",
    "SELECT 1 IN (1, 'bad')",
    "SELECT 1 NOT IN (1, 'bad') LIMIT 0",
    'SELECT 1 IN (true, false)',
    'SELECT 1 NOT IN (true, false)',
    'CREATE TABLE membership (id int, big bigint, label text)',
    "INSERT INTO membership VALUES (1, 1, '1'), (2, 3, 'bad'), (NULL, 2, NULL)",
    'SELECT id, id IN (1, 3), id NOT IN (1, 3) FROM membership ORDER BY id',
    'SELECT id FROM membership WHERE id IN (1, 2) ORDER BY id',
    'SELECT id, id IN (big, 7), id NOT IN (big, 7) FROM membership ORDER BY id',
    'SELECT id, id IN (big, 1, 2), id NOT IN (big, 1, 2) FROM membership ORDER BY id',
    'SELECT id, NULL IN (id, big), NULL NOT IN (id, big) FROM membership ORDER BY id',
    "SELECT id, 1 IN (1, label::int) FROM membership ORDER BY id",
    "SELECT id, 1 NOT IN (1, label::int) FROM membership ORDER BY id",
    "SELECT id, 1 IN (label::int, 1, 2) FROM membership ORDER BY id",
    'SELECT DISTINCT id IN (1, 2) FROM membership ORDER BY 1',
    'SELECT a.id, b.id FROM membership AS a JOIN membership AS b ON a.id IN (b.id, 3) ORDER BY 1, 2',
    'DROP TABLE membership',
]


def check_protocol(reference_port, squeal_port):
    cases = [
        ('SELECT $1 IN (1, 2)', (), [b'2']),
        ('SELECT $1 NOT IN (1, NULL)', (), [b'2']),
        ('SELECT 1 IN ($1, $2)', (), [b'1', None]),
        ('SELECT $1 IN ($2, $3)', (), [b'a', b'a', b'b']),
        ('SELECT $1 IN (NULL, 2::bigint)', (), [b'2']),
        ('SELECT $1 IN (1, 2)', (20,), [b'2147483648']),
        ('SELECT $1 IN (1, 2)', (), [None]),
        ('SELECT $1 IN (n, b) FROM in_protocol', (), [b'1']),
        ('SELECT $1 IN (n, 2, 3) FROM in_protocol', (), [b'1']),
        ('SELECT $1 IN (n, 2::bigint, 3) FROM in_protocol', (), [b'1']),
        ('SELECT $1 IN ($1::bigint, 1)', (), [b'1']),
        ('SELECT $1::int IN ($1, 2)', (), [b'1']),
        ('SELECT 1 IN (1, $1::text::int)', (), [b'2']),
    ]

    def observe(port, sql, oids, values):
        client = Client(port)
        try:
            client.send('Q', b'CREATE TABLE in_protocol (n int, b bigint)\0')
            client.read_until({'Z'})
            client.send('Q', b'INSERT INTO in_protocol VALUES (1, 2)\0')
            client.read_until({'Z'})
            client.events.clear()
            for step in [lambda: client.parse(sql, oids),
                         lambda: client.describe('S'),
                         lambda: client.bind(values),
                         lambda: client.describe('P'),
                         lambda: client.execute()]:
                if step()[-1]['tag'] == 'E':
                    break
            client.sync()
            result = []
            for event in client.events:
                if event['direction'] != 'backend':
                    continue
                if event['tag'] == 'E':
                    result.append(('E', event['fields']['C']))
                else:
                    result.append((event['tag'], event['body_hex']))
            client.send('Q', b'DROP TABLE in_protocol\0')
            client.read_until({'Z'})
            return result
        finally:
            client.close()

    for sql, oids, values in cases:
        expected = observe(reference_port, sql, oids, values)
        actual = observe(squeal_port, sql, oids, values)
        if actual != expected:
            raise AssertionError(f'IN protocol: {sql}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    print(f'{len(cases)} IN protocol conversations matched metadata, results and error phases/codes.')
    # Existing planner gap: PostgreSQL folds this bound constant at Bind;
    # Squeal evaluates it at Execute. Keep the phase difference explicit.
    sql = 'SELECT 1 IN (1, $1::text::int)'
    expected = observe(reference_port, sql, (), [b'bad'])
    actual = observe(squeal_port, sql, (), [b'bad'])
    assert [tag for tag, _ in expected] == ['1', 't', 'T', 'E', 'Z'], expected
    assert [tag for tag, _ in actual] == ['1', 't', 'T', '2', 'T', 'E', 'Z'], actual
    assert expected[-2:] == actual[-2:] == [('E', '22P02'), ('Z', '49')]
    print('Known planner gap: constant cast fails at PostgreSQL Bind / Squeal Execute, both 22P02.')
