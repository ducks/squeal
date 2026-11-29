"""Whole-row duplicate elimination with independent PostgreSQL comparison."""

QUERIES = [
    'CREATE TABLE distinct_rows (n int, big bigint, label text, flag bool)',
    "INSERT INTO distinct_rows VALUES (2, 2, 'two', true), (1, 1, 'one', false), (2, 2, 'two', true), (NULL, NULL, NULL, NULL), (NULL, NULL, NULL, NULL), (2, 3, 'other', false), (1, 1, 'one', false)",
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n DESC',
    'SELECT DISTINCT flag FROM distinct_rows ORDER BY flag',
    'SELECT DISTINCT label FROM distinct_rows ORDER BY label',
    'SELECT DISTINCT big FROM distinct_rows ORDER BY big',
    'SELECT DISTINCT * FROM distinct_rows ORDER BY n, big, label, flag',
    'SELECT DISTINCT n, flag FROM distinct_rows ORDER BY 1, 2',
    'SELECT DISTINCT n, big, label, flag FROM distinct_rows ORDER BY 4 DESC, 3, 2, 1',
    'SELECT ALL n FROM distinct_rows ORDER BY n',
    'SELECT ALL * FROM distinct_rows ORDER BY n, big, label, flag',
    'SELECT DISTINCT n AS number FROM distinct_rows ORDER BY number',
    'SELECT DISTINCT n AS "Number" FROM distinct_rows ORDER BY "Number"',
    'SELECT DISTINCT n AS big FROM distinct_rows ORDER BY big',
    'SELECT DISTINCT n AS number FROM distinct_rows ORDER BY distinct_rows.n',
    'SELECT DISTINCT COALESCE(n, 0) AS number FROM distinct_rows ORDER BY COALESCE(n, 0)',
    'SELECT DISTINCT COALESCE(n, 0) AS number FROM distinct_rows ORDER BY number',
    'SELECT DISTINCT n::bigint FROM distinct_rows ORDER BY n::bigint',
    'SELECT DISTINCT n, n FROM distinct_rows ORDER BY n',
    'SELECT DISTINCT n AS x, n AS x FROM distinct_rows ORDER BY x',
    'SELECT DISTINCT n FROM distinct_rows WHERE flag ORDER BY n',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n LIMIT 1 OFFSET 1',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n DESC LIMIT 2 OFFSET 1',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n LIMIT ALL OFFSET 2',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n LIMIT NULL OFFSET NULL',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n LIMIT 0',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY n OFFSET 100',
    'SELECT DISTINCT n FROM distinct_rows WHERE false ORDER BY n',
    'SELECT DISTINCT NULL::int, NULL::text ORDER BY 1, 2',
    'SELECT DISTINCT 1, true, NULL ORDER BY 1, 2, 3',
    'SELECT DISTINCT 1 FROM distinct_rows',
    'SELECT DISTINCT a.n FROM distinct_rows AS a JOIN distinct_rows AS b ON a.n = b.n ORDER BY a.n',
    'SELECT DISTINCT a.n, b.flag FROM distinct_rows AS a, distinct_rows AS b ORDER BY a.n, b.flag',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY big',
    'SELECT DISTINCT n AS big FROM distinct_rows ORDER BY distinct_rows.big',
    'SELECT DISTINCT n FROM distinct_rows WHERE false ORDER BY big',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY big LIMIT 0',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY COALESCE(n, 0)',
    'SELECT DISTINCT n::bigint FROM distinct_rows ORDER BY n',
    'SELECT DISTINCT n AS x, big AS x FROM distinct_rows ORDER BY x',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY 0',
    'SELECT DISTINCT n FROM distinct_rows ORDER BY 2',
    "SELECT DISTINCT n FROM distinct_rows ORDER BY '1'",
    'SELECT DISTINCT n FROM distinct_rows ORDER BY missing',
    'SELECT DISTINCT n FROM distinct_rows LIMIT -1',
    'SELECT DISTINCT n FROM distinct_rows OFFSET -1',
    'SELECT DISTINCT +1 ORDER BY +1',
    'SELECT DISTINCT 1 ORDER BY +1',
    "SELECT DISTINCT 'x' ORDER BY 'x'::text",
    'SELECT DISTINCT NULL ORDER BY NULL::text',
    "SELECT DISTINCT 'x' AS a, 'x'::text AS a ORDER BY a",
    "SELECT DISTINCT 'x' AS a, 'x' AS a ORDER BY a",
    "SELECT DISTINCT 'x'::text ORDER BY 'x'::text",
    "SELECT DISTINCT 'x' ORDER BY 1, 'x'::text",
    'SELECT DISTINCT n FROM distinct_rows ORDER BY big, missing',
    'DROP TABLE distinct_rows',
]

SCRIPTS = [
    '''CREATE TABLE distinct_tx (n int, hidden int);
INSERT INTO distinct_tx VALUES (1, 10), (1, 20);
BEGIN;
INSERT INTO distinct_tx VALUES (2, 30), (2, 40);
SELECT DISTINCT n FROM distinct_tx ORDER BY n;
ROLLBACK;
SELECT DISTINCT n FROM distinct_tx ORDER BY n;
BEGIN;
INSERT INTO distinct_tx VALUES (3, 50);
SELECT DISTINCT n FROM distinct_tx ORDER BY hidden LIMIT 0;
SELECT DISTINCT n FROM distinct_tx ORDER BY n;
COMMIT;
SELECT DISTINCT n FROM distinct_tx ORDER BY n;
DROP TABLE distinct_tx;
''',
    '\\t off\n'
    'CREATE TABLE distinct_header (n bigint, label text, flag bool);\n'
    'SELECT DISTINCT n AS number, label AS name, flag AS enabled FROM distinct_header ORDER BY 1, 2, 3;\n'
    'INSERT INTO distinct_header VALUES (1, NULL, true), (1, NULL, true);\n'
    'SELECT DISTINCT n AS number, label AS name, flag AS enabled FROM distinct_header ORDER BY 1, 2, 3;\n'
    'SELECT DISTINCT * FROM distinct_header ORDER BY 1, 2, 3 LIMIT 0;\n'
    'DROP TABLE distinct_header;\n',
]
