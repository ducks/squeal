"""Searched CASE behavior compared with independent PostgreSQL processes."""

QUERIES = [
    'SELECT CASE WHEN true THEN 1 ELSE 2 END',
    'SELECT CASE WHEN false THEN 1 ELSE 2 END',
    'SELECT CASE WHEN NULL THEN 1 ELSE 2 END',
    'SELECT CASE WHEN false THEN 1 END, CASE WHEN true THEN NULL END',
    'SELECT CASE WHEN true THEN 1 WHEN true THEN 2 ELSE 3 END',
    'SELECT CASE WHEN NULL THEN 1 WHEN false THEN 2 WHEN true THEN 3 ELSE 4 END',
    "SELECT CASE WHEN 'yes' THEN 'selected' ELSE 'other' END",
    "SELECT CASE WHEN 'off' THEN 'selected' ELSE 'other' END",
    'SELECT CASE WHEN true THEN NULL ELSE NULL END',
    'SELECT CASE WHEN true THEN 1 ELSE NULL::bigint END',
    'SELECT CASE WHEN false THEN 2147483648 ELSE 1 END',
    'SELECT CASE WHEN true THEN NULL::int ELSE 2147483648 END',
    "SELECT CASE WHEN true THEN '8' ELSE 1 END",
    "SELECT CASE WHEN false THEN 1 ELSE '8' END",
    'SELECT CASE WHEN true THEN true ELSE NULL END',
    'SELECT CASE WHEN true THEN CASE WHEN false THEN 1 ELSE 2 END ELSE 3 END',
    'SELECT CASE WHEN CASE WHEN true THEN false ELSE true END THEN 1 ELSE 2 END',
    'SELECT COALESCE(CASE WHEN false THEN 1 END, 4)',
    'SELECT NULLIF(CASE WHEN true THEN 1 ELSE 2 END, 1)',
    'SELECT CASE WHEN true THEN 1 ELSE 2 END::bigint::text',
    'SELECT 7 LIMIT CASE WHEN true THEN 1 ELSE 0 END OFFSET CASE WHEN false THEN 1 ELSE 0 END',
    'SELECT CASE WHEN 1 THEN 1 ELSE 2 END',
    "SELECT CASE WHEN 'true'::text THEN 1 ELSE 2 END",
    "SELECT CASE WHEN 'invalid' THEN 1 ELSE 2 END",
    'SELECT CASE WHEN true THEN 1 ELSE false END',
    'SELECT CASE WHEN true THEN false ELSE 1 END',
    "SELECT CASE WHEN true THEN 1 ELSE 'invalid' END",
    'SELECT CASE WHEN true THEN 1 ELSE missing END',
    'SELECT CASE WHEN true THEN 1 WHEN missing THEN 2 ELSE 3 END',
    'CREATE TABLE case_rows (n int, flag bool, raw text, big bigint)',
    "INSERT INTO case_rows VALUES (1, true, 'invalid', 11), (2, false, '2', 22), (3, NULL, '3', NULL)",
    'SELECT n, CASE WHEN flag THEN 1 ELSE raw::int END FROM case_rows ORDER BY n',
    'SELECT n, CASE WHEN flag THEN 1 WHEN raw::bool THEN 2 ELSE 3 END FROM case_rows WHERE n = 1',
    'SELECT n, CASE WHEN flag THEN 1 WHEN n = 2 THEN 2 ELSE raw::int END FROM case_rows ORDER BY n',
    'SELECT n, CASE WHEN flag THEN big ELSE n END FROM case_rows ORDER BY n',
    'SELECT n FROM case_rows WHERE CASE WHEN flag THEN true WHEN n = 2 THEN true ELSE false END ORDER BY n',
    'SELECT CASE WHEN flag THEN big ELSE n END AS chosen FROM case_rows ORDER BY chosen DESC LIMIT 2 OFFSET 1',
    'SELECT DISTINCT CASE WHEN flag THEN 1 ELSE 2 END AS chosen FROM case_rows ORDER BY chosen',
    'SELECT DISTINCT CASE WHEN flag THEN 1 ELSE 2 END FROM case_rows ORDER BY CASE WHEN flag THEN 1 ELSE 2 END',
    'SELECT a.n, b.n FROM case_rows AS a JOIN case_rows AS b ON CASE WHEN a.flag THEN a.n = b.n ELSE false END ORDER BY a.n, b.n',
    'SELECT CASE WHEN flag THEN raw::int ELSE n END FROM case_rows WHERE n = 1',
    'SELECT CASE WHEN flag THEN raw::int ELSE n END FROM case_rows WHERE false',
    'SELECT CASE WHEN flag THEN raw::int ELSE n END FROM case_rows LIMIT 0',
    'SELECT CASE WHEN true THEN n ELSE missing END FROM case_rows WHERE false',
    'SELECT CASE WHEN true THEN n WHEN n THEN 2 ELSE 3 END FROM case_rows LIMIT 0',
    'SELECT n FROM case_rows LIMIT CASE WHEN flag THEN 1 ELSE 0 END',
    'SELECT n FROM case_rows OFFSET CASE WHEN false THEN n ELSE 0 END',
    'SELECT CASE WHEN flag THEN n ELSE big END AS chosen, CASE WHEN flag THEN n ELSE big END AS chosen FROM case_rows ORDER BY chosen',
    'SELECT CASE WHEN flag THEN n ELSE big END AS chosen, CASE WHEN flag THEN big ELSE n END AS chosen FROM case_rows ORDER BY chosen',
    'CREATE TABLE case_insert (n int)',
    'INSERT INTO case_insert VALUES (CASE WHEN true THEN 1 ELSE 2 END), (CASE WHEN false THEN 1 ELSE 2 END)',
    "INSERT INTO case_insert VALUES (CASE WHEN true THEN 3 ELSE 4 END), (CASE WHEN true THEN 'invalid'::text::int ELSE 4 END)",
    'SELECT n FROM case_insert ORDER BY n',
    'DROP TABLE case_insert',
    'DROP TABLE case_rows',
]

SCRIPTS = [
    '''CREATE TABLE case_tx (n int);
BEGIN;
INSERT INTO case_tx VALUES (CASE WHEN true THEN 1 ELSE 2 END);
COMMIT;
BEGIN;
INSERT INTO case_tx VALUES (CASE WHEN false THEN 1 ELSE 2 END);
ROLLBACK;
SELECT n FROM case_tx ORDER BY n;
BEGIN;
INSERT INTO case_tx VALUES (3);
SELECT CASE WHEN true THEN 1 ELSE missing END;
SELECT n FROM case_tx ORDER BY n;
COMMIT;
SELECT n FROM case_tx ORDER BY n;
DROP TABLE case_tx;
''',
    '\\t off\n'
    'SELECT CASE WHEN true THEN 1 ELSE 2 END, CASE WHEN false THEN 1 END;\n'
    'SELECT CASE WHEN true THEN 1 ELSE 2 END::bigint::text;\n'
    'CREATE TABLE case_header (flag bool, n int, big bigint, label text);\n'
    'SELECT CASE WHEN flag THEN n ELSE big END, CASE WHEN flag THEN label END FROM case_header;\n'
    'DROP TABLE case_header;\n',
]
