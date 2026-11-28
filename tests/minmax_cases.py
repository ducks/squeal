"""Independent GREATEST/LEAST cases for the shared PostgreSQL comparison runner."""

QUERIES = [
    'SELECT GREATEST(NULL), LEAST(NULL), GREATEST(NULL, NULL)',
    'SELECT GREATEST(7), LEAST(7)',
    'SELECT GREATEST(NULL, 0, -2), LEAST(NULL, 0, -2)',
    'SELECT GREATEST(false, NULL, true), LEAST(true, NULL, false)',
    'SELECT GREATEST(2, 9, 2, NULL), LEAST(2, 9, 2, NULL)',
    'SELECT GREATEST(1, NULL::bigint), LEAST(NULL::int, 2147483648)',
    'SELECT GREATEST(-9223372036854775808, 9223372036854775807), LEAST(-9223372036854775808, 9223372036854775807)',
    "SELECT GREATEST('2', 10), LEAST('2', 10)",
    "SELECT GREATEST('2', '10'), LEAST('2', '10')",
    "SELECT GREATEST('Z', 'a', ''), LEAST('Z', 'a', '')",
    "SELECT GREATEST('é', 'z'), LEAST('é', 'z')",
    'SELECT GREATEST(NULL::int, NULL::bigint), LEAST(NULL::int, NULL::bigint)',
    'SELECT GREATEST(COALESCE(NULL, 2), LEAST(4, 3))',
    'SELECT 8 LIMIT LEAST(1, 2) OFFSET GREATEST(0, NULL)',
    'SELECT GREATEST(1, true)',
    'SELECT LEAST(false, 1)',
    "SELECT GREATEST('x'::text, 1)",
    "SELECT LEAST(1, 'invalid')",
    'SELECT GREATEST(1, missing)',
    'SELECT GREATEST()',
    'SELECT LEAST()',
    'CREATE TABLE minmax_values (n int, a int, b bigint, raw text)',
    "INSERT INTO minmax_values VALUES (1, NULL, 8, '1'), (2, 0, NULL, 'invalid'), (3, NULL, NULL, NULL)",
    'SELECT n, GREATEST(a, b), LEAST(a, b, -1) FROM minmax_values ORDER BY n',
    'SELECT n FROM minmax_values WHERE GREATEST(a, b, 0) = 0 ORDER BY n',
    'SELECT n FROM minmax_values ORDER BY LEAST(a, b, -1), n LIMIT 2',
    'SELECT GREATEST(a, b), LEAST(a, b) FROM minmax_values WHERE false',
    'SELECT * FROM minmax_values LIMIT LEAST(a, 1)',
    'SELECT * FROM minmax_values OFFSET GREATEST(b, 0)',
    "SELECT GREATEST(9223372036854775807, raw::bigint) FROM minmax_values WHERE n = 2",
    "SELECT LEAST(-9223372036854775808, raw::bigint) FROM minmax_values WHERE n = 2",
    "INSERT INTO minmax_values VALUES (4, GREATEST(1, 2), NULL, 'ok'), (5, LEAST(0, 'invalid'::text::int), NULL, 'no')",
    'SELECT n FROM minmax_values ORDER BY n',
    'DROP TABLE minmax_values',
    'CREATE TABLE minmax_keywords (greatest int, least int)',
    'INSERT INTO minmax_keywords VALUES (4, 9)',
    'SELECT greatest, least, GREATEST(greatest, least), LEAST(greatest, least) FROM minmax_keywords',
    'DROP TABLE minmax_keywords',
]

SCRIPTS = [
    '''BEGIN;
CREATE TABLE minmax_transaction (n int);
INSERT INTO minmax_transaction VALUES (GREATEST(NULL, 7));
COMMIT;
BEGIN;
INSERT INTO minmax_transaction VALUES (LEAST(NULL, 8));
SELECT GREATEST(1, 'invalid'::text::int);
COMMIT;
SELECT n FROM minmax_transaction ORDER BY n;
DROP TABLE minmax_transaction;
''',
    '\\t off\nSELECT GREATEST(NULL, 1), LEAST(NULL, 1), GREATEST(1, 2)::bigint::text;\n',
]

WIRE_CASES = [
    ('GREATEST(NULL, NULL)', 25, None, 'greatest'),
    ('LEAST(NULL, NULL)', 25, None, 'least'),
    ('GREATEST(false, NULL, true)', 16, b't', 'greatest'),
    ('LEAST(true, NULL, false)', 16, b'f', 'least'),
    ('GREATEST(NULL, 0)', 23, b'0', 'greatest'),
    ('LEAST(NULL::bigint, 1)', 20, b'1', 'least'),
    ('GREATEST(1, NULL::bigint)', 20, b'1', 'greatest'),
    ('LEAST(NULL::int, NULL::bigint)', 20, None, 'least'),
    ("GREATEST('2', '10')", 25, b'2', 'greatest'),
    ('GREATEST(1, 2)::bigint::text', 25, b'2', 'greatest'),
]
