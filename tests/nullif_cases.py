"""Independent NULLIF cases for the shared real-PostgreSQL comparison runner."""

QUERIES = [
    'SELECT NULLIF(1, 1), NULLIF(1, 2)',
    'SELECT NULLIF(NULL, NULL), NULLIF(NULL, 1), NULLIF(1, NULL)',
    'SELECT NULLIF(false, true), NULLIF(false, false), NULLIF(true, NULL)',
    "SELECT NULLIF('same', 'same'), NULLIF('first', 'second')",
    "SELECT NULLIF('1', '01'), NULLIF(false, 'f')",
    'SELECT NULLIF(1, 2::bigint), NULLIF(1::bigint, 2)',
    'SELECT NULLIF(1, 1::bigint), NULLIF(1::bigint, 1)',
    'SELECT NULLIF(-2147483648, 2147483648), NULLIF(9223372036854775807, -9223372036854775808)',
    "SELECT NULLIF('1', 2::bigint), NULLIF(1::bigint, '2')",
    'SELECT NULLIF(NULLIF(1, 2), 1), COALESCE(NULLIF(1, 1), 9)',
    'SELECT NULLIF(1, true)',
    "SELECT NULLIF(1, '2'::text)",
    "SELECT NULLIF(1, 'bad')",
    'SELECT NULLIF(NULL, missing)',
    'SELECT 8 LIMIT NULLIF(0, 0)',
    'CREATE TABLE nullif_values (seq int, a int, b bigint, label text)',
    "INSERT INTO nullif_values VALUES (1, 2, 2, '2'), (2, 0, 9, 'bad'), (3, NULL, NULL, 'bad'), (4, 7, NULL, NULL)",
    'SELECT seq, NULLIF(a, b), NULLIF(b, a) FROM nullif_values ORDER BY seq',
    'SELECT seq FROM nullif_values WHERE NULLIF(a, b) IS NULL ORDER BY seq',
    'SELECT seq FROM nullif_values ORDER BY NULLIF(a, b), seq LIMIT 2',
    'SELECT NULLIF(a, b) FROM nullif_values WHERE false',
    'SELECT * FROM nullif_values LIMIT NULLIF(a, 0)',
    'SELECT NULLIF(a, label::int) FROM nullif_values WHERE seq = 3',
    'SELECT NULLIF(a, label::int) FROM nullif_values WHERE seq = 2',
    "INSERT INTO nullif_values VALUES (5, NULLIF(8, 9), NULL, 'ok'), (6, NULLIF(NULL::int, 'bad'::text::int), NULL, 'failed')",
    'SELECT seq FROM nullif_values ORDER BY seq',
    'DROP TABLE nullif_values',
    'CREATE TABLE nullif_columns (nullif int)',
    'INSERT INTO nullif_columns VALUES (7)',
    'SELECT nullif, NULLIF(nullif, 0) FROM nullif_columns',
    'DROP TABLE nullif_columns',
]

SCRIPTS = [
    '\\t off\nSELECT NULLIF(1, 2), NULLIF(1, 2)::bigint::text;\n',
    '''CREATE TABLE nullif_tx (n int);
BEGIN;
INSERT INTO nullif_tx VALUES (NULLIF(1, 2));
SELECT NULLIF(NULL::int, 'bad'::text::int);
COMMIT;
SELECT n FROM nullif_tx;
DROP TABLE nullif_tx;
''',
]

WIRE_CASES = [
    ('NULLIF(NULL, NULL)', 25, None, 'nullif'),
    ('NULLIF(1, 1)', 23, None, 'nullif'),
    ('NULLIF(0, 1)', 23, b'0', 'nullif'),
    ('NULLIF(false, true)', 16, b'f', 'nullif'),
    ('NULLIF(1, 2::bigint)', 23, b'1', 'nullif'),
    ('NULLIF(1::bigint, 2)', 20, b'1', 'nullif'),
    ("NULLIF('1', 2::bigint)", 20, b'1', 'nullif'),
    ('NULLIF(NULL::int, 2::bigint)', 23, None, 'nullif'),
    ('NULLIF(1, 2)::bigint::text', 25, b'1', 'nullif'),
]
