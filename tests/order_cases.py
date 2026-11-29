"""SQL92 output-name and ordinal ordering through real PostgreSQL and Squeal."""

QUERIES = [
    'CREATE TABLE ordering (a int, b int, flag bool, label text)',
    "INSERT INTO ordering VALUES (3, 1, true, 'C'), (1, 3, false, 'A'), (2, 2, NULL, 'B'), (NULL, 0, true, NULL)",
    'SELECT a AS b, b AS a FROM ordering ORDER BY b',
    'SELECT a AS b, b AS a FROM ordering ORDER BY ordering.b',
    'SELECT a AS key FROM ordering ORDER BY key DESC LIMIT 2 OFFSET 1',
    'SELECT a AS "Key" FROM ordering ORDER BY "Key"',
    'SELECT a AS "Key" FROM ordering ORDER BY key',
    'SELECT * FROM ordering ORDER BY 2 DESC',
    'SELECT ordering.*, a AS last FROM ordering ORDER BY 5',
    'SELECT a, a FROM ordering ORDER BY a',
    'SELECT a AS x, a AS x FROM ordering ORDER BY x',
    'SELECT a AS x, b AS x FROM ordering ORDER BY x',
    'SELECT a AS x, b AS x FROM ordering WHERE false ORDER BY x LIMIT 0',
    'SELECT a AS x, a::bigint AS x FROM ordering ORDER BY x',
    'SELECT COALESCE(a, 0) AS x, COALESCE(a, 0) AS x FROM ordering ORDER BY x',
    'SELECT COALESCE(a, 0) AS x, COALESCE(a, 1) AS x FROM ordering ORDER BY x',
    'SELECT label FROM ordering ORDER BY a',
    'SELECT a AS x FROM ordering ORDER BY COALESCE(x, 0)',
    'SELECT a AS b FROM ordering ORDER BY COALESCE(b, 0)',
    'SELECT flag AS enabled, a FROM ordering ORDER BY enabled DESC, 2',
    'SELECT label AS name FROM ordering ORDER BY name DESC',
    'SELECT a FROM ordering ORDER BY (1) DESC',
    'SELECT 7 ORDER BY 1',
    'SELECT a FROM ordering ORDER BY +1, a',
    'SELECT 7 ORDER BY +0',
    'SELECT 1 AS x, +1 AS x ORDER BY x',
    'SELECT 7 ORDER BY 0',
    'SELECT 7 ORDER BY -1',
    'SELECT 7 ORDER BY 2',
    'SELECT 7 ORDER BY 2147483648',
    "SELECT 7 ORDER BY '1'",
    'SELECT 7 ORDER BY NULL',
    'SELECT 7 ORDER BY true',
    'SELECT 7 ORDER BY 1::int',
    'SELECT 7 ORDER BY NULL::int',
    'SELECT a FROM ordering WHERE false ORDER BY 0 LIMIT 0',
    'DROP TABLE ordering',
]

SCRIPTS = [
    '''CREATE TABLE order_tx (n int);
BEGIN;
INSERT INTO order_tx VALUES (1);
SELECT n FROM order_tx ORDER BY 2;
COMMIT;
SELECT n FROM order_tx ORDER BY 1;
DROP TABLE order_tx;
''',
    '\\t off\n'
    'CREATE TABLE order_header (n bigint, label text);\n'
    'SELECT n AS number, label AS name FROM order_header ORDER BY name, 1;\n'
    'DROP TABLE order_header;\n',
]
