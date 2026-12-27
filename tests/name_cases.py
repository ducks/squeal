"""Real PostgreSQL comparisons for catalog name values."""
from extended_protocol_reference import Client

LONG = 'x' * 64
QUERIES = [f"SELECT '{value}'::name, '{value}'::text::name" for value in [
    '', 'Mixed Case', ' with spaces ', 'é' * 32, '東京' * 22, 'x' * 63, LONG,
    'x' * 62 + 'é', 'x' * 61 + 'é', '😀' * 16,
]] + [
    "SELECT '1'::name::int, 't'::name::bool, '4294967295'::name::oid",
    'SELECT 42::name, true::name, 42::oid::name',
    "SELECT 'Mixed Case'::name = 'mixed case'::name, 'a'::name < 'b'::name",
    "SELECT 'a'::name = 'a'::text, 'a'::text = 'a'::name",
    f"SELECT '{LONG}'::name = '{LONG}'::text, '{LONG}'::name = '{LONG}'",
    "SELECT COALESCE(NULL::name, 'x'::text), COALESCE(NULL::text, 'x'::name)",
    f"SELECT COALESCE(NULL::name, '{LONG}'::text), COALESCE(NULL::text, '{LONG}'::name)",
    f"SELECT '{LONG}'::name IN ('{LONG}'::text, 'y'), '{LONG}'::name IN ('{LONG}'::text)",
    f"SELECT '{LONG}'::text IN ('{LONG}'::name, 'y'), '{LONG}'::text NOT IN ('{LONG}'::name, NULL)",
    f"SELECT NULLIF('{LONG}'::name, '{LONG}'::text), NULLIF('{LONG}'::text, '{LONG}'::name)",
    "SELECT GREATEST('a'::name, 'b'::text), LEAST('b'::text, 'a'::name)",
    "SELECT CASE WHEN true THEN 'x'::text ELSE NULL::name END",
    "SELECT pg_input_is_valid('1'::name, 'int'::name)",
    'CREATE TABLE name_values (label name, plain text)',
    f"INSERT INTO name_values VALUES ('{LONG}', '{LONG}'), ('é', 'é'), ('a', 'a'), (NULL, NULL)",
    "INSERT INTO name_values (label) VALUES (42), (true), (1::oid), ('hello'::text)",
    'SELECT * FROM name_values ORDER BY label',
    'SELECT label = plain, label IN (plain, NULL) FROM name_values ORDER BY label',
    'SELECT DISTINCT label FROM name_values ORDER BY label',
    'SELECT a.label, b.label FROM name_values AS a LEFT JOIN name_values AS b ON a.label = b.plain ORDER BY 1, 2',
    "SELECT label FROM name_values WHERE label ~ '.*' ORDER BY label",
    "SELECT label FROM name_values WHERE label !~ '.*'",
    "SELECT label FROM name_values WHERE label ~ '[0-9]' ORDER BY label",
    "SELECT label FROM name_values WHERE label ~ '.*ell.*'",
    f"SELECT '{LONG}'::name ~ '{LONG}', '{LONG}'::name !~ '{LONG}'",
    "SELECT 'x'::name !~ NULL, NULL::name !~ '[a-z]'",
    "SELECT 'id_009'::name ~ '^[a-zA-Z_]+[0-9]+$', 'é'::name ~ '[^a-z]'",
    "SELECT ']'::text ~ '[]-]', '-a'::varchar !~ '^[-a]*$', 'A' ~ '[a-z]'::name",
    "SELECT 'x'::name !~ '[z-a]'",
    "SELECT 'x'::name ~ '[a-b-c]'",
    "SELECT 'x'::name ~ '[a'",
    "SELECT 'x'::name !~ 1",
    'DROP TABLE name_values',
]

SCRIPTS = ['\\t off\n'
           "SELECT 'x'::name, COALESCE(NULL::name, 'x'::text), NULLIF('x'::name, 'y'::text);\n"]


def check_protocol(reference_port, squeal_port):
    cases = [("SELECT 'x'::name !~ 1", [], [], [], [])]
    for value in [b'', b'x' * 63, b'x' * 64, ('é' * 32).encode(), None, b'bad\0name', b'\xff']:
        for binary in [0, 1]:
            cases.append(('SELECT $1', [19], [value], [binary], [binary]))
    for fmt in [0, 1]:
        for op in ['~', '!~']:
            cases.append((f'SELECT $1::name {op} $2', [], [b'id_5', b'[0-9]'], [fmt], [fmt]))
    for sql in [
        "SELECT $1 = 'x'::name", "SELECT COALESCE($1, 'x'::name)",
        "SELECT COALESCE(NULL::name, $1::text)",
        "SELECT COALESCE(NULL::text, $1::name)",
        "SELECT NULLIF($1::name, 'y'::text)",
        "SELECT GREATEST($1::name, 'y'::text)",
        "SELECT $1 IN ('x'::name, 'y')",
    ]:
        cases.append((sql, [], [LONG.encode()], [], []))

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
    for case in cases:
        expected, actual = observe(reference_port, *case), observe(squeal_port, *case)
        if actual != expected:
            raise AssertionError(f'name protocol: {case!r}\nPostgreSQL: {expected!r}\nSqueal: {actual!r}')
    print(f'{len(cases)} name protocol conversations matched metadata, values and error phases/codes.')
