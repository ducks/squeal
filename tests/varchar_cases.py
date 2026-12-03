"""PostgreSQL comparisons for varchar lengths, coercion and wire metadata."""

import struct
from extended_protocol_reference import Client


QUERIES = [
    "SELECT 'abc'::varchar, 'abc'::character varying, varchar 'abc'",
    "SELECT 'abcdef'::varchar(3), 'abcdef'::character varying(3)",
    "SELECT 'abcdef'::text::varchar(3), 'abcdef'::varchar::varchar(3)",
    "SELECT ''::varchar(1), 'a  '::varchar(3), 'a  '::varchar(1)",
    "SELECT 'é東京😀'::varchar(3), 'é東京😀'::varchar(1)",
    "SELECT 'éx'::varchar(1), 'éx'::varchar(2)",
    "SELECT 123::varchar, 123::varchar(2), true::varchar(3)",
    "SELECT (-32768)::smallint::varchar(3), 42::oid::varchar, 'boolin'::regproc::varchar(3)",
    "SELECT '42'::varchar::int, 'true'::varchar::bool, '42'::varchar::smallint",
    "SELECT '42'::varchar::oid, 'booleq'::varchar::regproc",
    "SELECT 'hello'::varchar::name, 'hello'::name::varchar(3)",
    "SELECT 'x'::varchar::\"char\", 'x'::\"char\"::varchar(1)",
    "SELECT NULL::varchar(2), NULL::text::varchar(2), NULL::varchar(2)::text",
    "SELECT 'a'::varchar = 'a'::text, 'a'::text = 'a'::varchar",
    "SELECT 'a'::varchar = 'a'::name, 'a'::name = 'a'::varchar",
    "SELECT 'a '::varchar = 'a'::varchar, 'a '::varchar > 'a'::varchar",
    "SELECT 'abc'::varchar(2) = 'ab'::varchar(3)",
    "SELECT 'a'::varchar IN ('b'::text, 'a'), 'a'::varchar NOT IN ('b', NULL)",
    "SELECT 'a'::name IN ('a'::varchar, 'b'), 'a'::varchar IN ('a'::name, 'b')",
    "SELECT COALESCE(NULL::varchar, 'x'::text), COALESCE(NULL::text, 'x'::varchar)",
    "SELECT COALESCE(NULL::varchar(2), 'x'::varchar(2)), COALESCE(NULL::varchar(2), 'abc'::varchar(3))",
    "SELECT COALESCE(NULL::varchar, 'x'::name), COALESCE(NULL::name, 'x'::varchar)",
    "SELECT NULLIF('a'::varchar, 'b'::varchar), NULLIF('a'::varchar, 'a'::text)",
    "SELECT NULLIF('a'::varchar, 'b'::name), NULLIF('a'::name, 'b'::varchar)",
    "SELECT GREATEST('a'::varchar(2), 'b'::varchar(2)), LEAST('a'::varchar, 'b'::text)",
    "SELECT CASE WHEN true THEN 'a'::varchar(2) ELSE 'b'::varchar(2) END",
    "SELECT CASE WHEN false THEN 'a'::varchar(2) ELSE 'abc'::varchar(3) END",
    "SELECT pg_input_is_valid('abcdef', 'varchar'), pg_input_is_valid('é', 'character varying')",
    "SELECT varcharin('abcdef', 0, -1), varcharin('abcdef', 0, 3)",
    "SELECT varcharin('ab', 0, 6), varcharin('ab ', 0, 6), varcharin('é😀', 0, 6)",
    "SELECT varcharin('   ', 0, 4), varcharin('', 0, 4)",
    "SELECT varcharin('abc', 0, 6)",
    "SELECT varcharin('é😀x', 0, 6)",
    "SELECT varcharin('abc', 0, 4)",
    "SELECT varcharin('abc', 1043, -1), varcharin('abc', 12345, -1)",
    "SELECT varcharin(NULL, 0, 6), varcharin('abc', NULL, 6), varcharin('abc', 0, NULL)",
    "SELECT pg_input_is_valid('ab', 'varchar(2)'), pg_input_is_valid('abc', 'varchar(2)')",
    "SELECT pg_input_is_valid('ab ', 'character varying(2)'), pg_input_is_valid('é😀', 'varchar(2)')",
    "SELECT pg_input_is_valid('é😀x', 'varchar(2)'), pg_input_is_valid(NULL, 'varchar(2)')",
    "SELECT * FROM pg_input_error_info('abc', 'varchar(2)')",
    "SELECT * FROM pg_input_error_info('ab ', 'character varying(2)')",
    'CREATE TABLE varchar_values (n int, bounded varchar(3), unlimited character varying)',
    "INSERT INTO varchar_values VALUES (1, 'abc', 'abcdef'), (2, 'é東京', '😀'), (3, NULL, NULL), (4, '', '')",
    "INSERT INTO varchar_values VALUES (5, 'ab  ', 'space'), (6, 'é東  ', 'unicode-space')",
    "INSERT INTO varchar_values VALUES (7, 123, 'number'), (8, true, 'boolean')",
    "INSERT INTO varchar_values VALUES (9, 'abcdef'::varchar(3), 'explicit')",
    'SELECT * FROM varchar_values ORDER BY n',
    'SELECT bounded::text, bounded::varchar(1), COALESCE(bounded, unlimited) FROM varchar_values ORDER BY n',
    'SELECT DISTINCT bounded FROM varchar_values ORDER BY bounded',
    'SELECT a.n, b.n FROM varchar_values AS a LEFT JOIN varchar_values AS b ON a.bounded = b.unlimited ORDER BY a.n, b.n',
    'DROP TABLE varchar_values',
    "SELECT 'x'::varchar(0)",
    "SELECT 'x'::varchar(-1)",
    "SELECT 'x'::varchar(10485761)",
    "SELECT 'x'::varchar(10485760)",
    "SELECT 'x'::character varying(0)",
    'CREATE TABLE varchar_character_column (character varchar(3))',
    "INSERT INTO varchar_character_column VALUES ('abc')",
    'SELECT character FROM varchar_character_column',
    'DROP TABLE varchar_character_column',
]

SCRIPTS = [
    '\\t off\n'
    "SELECT 'x'::varchar, 'xyz'::varchar(2), COALESCE(NULL::varchar, 'x'::text), NULLIF('x'::varchar, 'y'::varchar);\n",
    '''CREATE TABLE varchar_atomic (n int, value varchar(2));
INSERT INTO varchar_atomic VALUES (1, 'a');
INSERT INTO varchar_atomic VALUES (2, 'ok'), (3, 'bad');
SELECT * FROM varchar_atomic ORDER BY n;
INSERT INTO varchar_atomic VALUES (4, 'ab  '), (5, 'é😀 ');
INSERT INTO varchar_atomic VALUES (6, 'a\t');
INSERT INTO varchar_atomic VALUES (7, 'ab\t');
INSERT INTO varchar_atomic VALUES (8, 'ab ');
INSERT INTO varchar_atomic VALUES (9, 'bad'::text);
INSERT INTO varchar_atomic VALUES (10, 'bad'::varchar);
INSERT INTO varchar_atomic VALUES (11, 'bad'::varchar(2));
BEGIN;
INSERT INTO varchar_atomic VALUES (12, 'ok');
INSERT INTO varchar_atomic VALUES (13, 'long');
SELECT * FROM varchar_atomic;
ROLLBACK;
SELECT * FROM varchar_atomic ORDER BY n;
DROP TABLE varchar_atomic;
''',
]


def protocol_cases():
    cases = []
    for value in [b'', b'abc', b'a  ', 'é東京😀'.encode(), None, b'\xff', b'a\0b']:
        for binary in [0, 1]:
            for result_binary in [0, 1]:
                cases.append(('SELECT $1', [1043], [value], [binary], [result_binary]))
    for value in [b'', b'abcdef', b'ab  ', 'é東京😀'.encode(), None]:
        for binary in [0, 1]:
            cases.append(('SELECT $1::varchar(3)', [1043], [value], [binary], [binary]))
    for sql in [
        'SELECT $1::varchar', 'SELECT $1::character varying(2)',
        "SELECT $1 = 'a'::varchar", "SELECT $1 IN ('a'::varchar, 'b')",
        "SELECT COALESCE($1, 'a'::varchar)",
        "SELECT COALESCE($1::varchar, 'a'::text)",
        "SELECT COALESCE($1::text, 'a'::varchar)",
        "SELECT COALESCE($1::varchar(2), 'a'::varchar(2))",
        "SELECT COALESCE($1::varchar, 'a'::name)",
        "SELECT COALESCE($1::name, 'a'::varchar)",
        "SELECT NULLIF($1::varchar(2), 'b'::varchar(2))",
        "SELECT NULLIF($1::varchar, 'b'::name)",
        "SELECT NULLIF($1::name, 'b'::varchar)",
        "SELECT GREATEST($1::varchar(2), 'a'::varchar(2))",
        "SELECT LEAST($1::varchar(2), 'a'::varchar(3))",
        "SELECT CASE WHEN true THEN $1::varchar(2) ELSE 'a'::varchar(2) END",
    ]:
        cases.append((sql, [], [b'abcdef'], [], []))
    for value in [b'ab', b'ab ', 'é😀'.encode(), None]:
        for binary in [0, 1]:
            cases.append(('SELECT varcharin($1, 0, 6)', [], [value], [binary], [binary]))
    cases.append(('SELECT varcharin($1, $2, $3)', [], [b'ab', b'0', b'6'], [], []))
    cases.append(("SELECT pg_input_is_valid($1, 'varchar(2)')", [], [b'abc'], [], []))
    # Columns prevent PostgreSQL's custom-plan folding from replacing an
    # expression's typmod with the selected constant branch's typmod.
    for sql in [
        "SELECT varchar(2) 'abcd'::text",
        "SELECT varchar 'abcd'::varchar(2)",
        "SELECT character varying(2) 'abcd'::text",
        'SELECT varchar(2) 123',
        'SELECT varchar(2) NULL',
    ]:
        cases.append((sql, [], [], [], []))
    for sql in [
        'SELECT COALESCE(a, b) FROM varchar_protocol_values',
        'SELECT COALESCE(a, a) FROM varchar_protocol_values',
        'SELECT CASE WHEN flag THEN a ELSE b END FROM varchar_protocol_values',
        'SELECT CASE WHEN flag THEN a ELSE a END FROM varchar_protocol_values',
        'SELECT GREATEST(a, b), LEAST(a, a), NULLIF(a, b) FROM varchar_protocol_values',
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
    ports = sorted({reference_port, squeal_port})
    initialized = []
    try:
        for port in ports:
            client = Client(port)
            try:
                client.send('Q', b'CREATE TABLE varchar_protocol_values (a varchar(2), b varchar(3), flag bool)\0')
                events = client.read_until({'Z'})
                assert not any(e['tag'] == 'E' for e in events), events
                initialized.append(port)
                client.send('Q', b'INSERT INTO varchar_protocol_values VALUES (NULL, NULL, true)\0')
                events = client.read_until({'Z'})
                assert not any(e['tag'] == 'E' for e in events), events
            finally:
                client.close()
        for case in cases:
            expected, actual = observe(reference_port, *case), observe(squeal_port, *case)
            if actual != expected:
                raise AssertionError(f'varchar protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
        check_known_planner_gaps(reference_port, squeal_port)
    finally:
        for port in initialized:
            client = Client(port)
            try:
                client.send('Q', b'DROP TABLE varchar_protocol_values\0')
                events = client.read_until({'Z'})
                assert not any(e['tag'] == 'E' for e in events), events
            finally:
                client.close()
    print(f'{len(cases)} varchar protocol conversations matched metadata, values and error phases/codes.')


def check_known_planner_gaps(reference_port, squeal_port):
    # These guards record existing planner differences, not parity passes.
    if reference_port == squeal_port:
        return
    sql = 'INSERT INTO varchar_protocol_values (a) VALUES ($1)'
    expected = observe(reference_port, sql, [], [b'abc'], [], [])
    actual = observe(squeal_port, sql, [], [b'abc'], [], [])
    assert [tag for tag, _ in expected] == ['1', 't', 'n', 'E', 'Z'], expected
    assert [tag for tag, _ in actual] == ['1', 't', 'n', '2', 'n', 'E', 'Z'], actual
    assert expected[-2:] == actual[-2:] == [('E', '22001'), ('Z', '49')]

    sql = "SELECT COALESCE($1::varchar(2), 'abcd'::varchar(4))"
    expected = observe(reference_port, sql, [], [None], [], [])
    actual = observe(squeal_port, sql, [], [None], [], [])

    def descriptions(events):
        result = []
        for tag, payload in events:
            if tag == 'T':
                body = bytes.fromhex(payload)
                assert struct.unpack('!H', body[:2])[0] == 1
                end = body.index(b'\0', 2)
                table, attribute, oid, size, modifier, fmt = struct.unpack('!IhIhih', body[end + 1:])
                assert (table, attribute, size, fmt) == (0, 0, -1, 0)
                result.append((oid, modifier))
        return result

    assert descriptions(expected) == [(1043, -1), (1043, 8)], expected
    assert descriptions(actual) == [(1043, -1), (1043, -1)], actual
    assert [(tag, body) for tag, body in expected if tag != 'T'] == [
        (tag, body) for tag, body in actual if tag != 'T'
    ]
    assert [body for tag, body in actual if tag == 'D'] == ['00010000000461626364']
    print('Known planner gaps, no parity credit: oversized varchar assignment fails at PostgreSQL Bind / Squeal Execute; folded COALESCE portal typmod is 8 / -1 with equal rows.')
