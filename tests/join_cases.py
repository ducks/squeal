"""Independent INNER JOIN cases for the real PostgreSQL comparison runner."""

QUERIES = [
    'CREATE TABLE join_left (id int, key int, label text)',
    'CREATE TABLE join_right (key int, rank bigint, value text)',
    'CREATE TABLE join_third (key int, enabled bool)',
    'CREATE TABLE join_empty (key int, value text)',
    "INSERT INTO join_left VALUES (1, 2, 'a'), (2, 2, 'b'), (3, NULL, 'null'), (4, 7, 'unmatched')",
    "INSERT INTO join_right VALUES (2, 11, 'first'), (2, 12, 'second'), (NULL, 13, 'null'), (9, 14, 'unmatched')",
    'INSERT INTO join_third VALUES (2, true), (2, false), (9, true)',
    'SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON a.key = b.key ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank FROM join_left AS a INNER JOIN join_right AS b ON a.key = b.key ORDER BY a.id, b.rank',
    'SELECT a.*, b.* FROM join_left AS a JOIN join_right AS b ON a.key = b.key ORDER BY a.id, b.rank',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON a.key = b.key ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON a.key = b.key WHERE b.rank > 11 ORDER BY a.id DESC LIMIT 1 OFFSET 1',
    'SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON a.key IS NULL AND b.key IS NULL ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON NULLIF(a.key, b.key) IS NULL ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON true ORDER BY a.id, b.rank LIMIT 3',
    "SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON 't' ORDER BY a.id, b.rank LIMIT 2",
    'SELECT * FROM join_left AS a JOIN join_right AS b ON false',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON NULL',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON a.label::int = b.key LIMIT 0',
    'SELECT * FROM join_empty AS e, join_left AS a JOIN join_right AS b ON a.label::int = b.key',
    'SELECT * FROM join_left AS a JOIN join_empty AS e ON a.key = e.key',
    'SELECT * FROM join_empty AS e JOIN join_left AS a ON e.key = a.key',
    'SELECT a.id, b.rank FROM join_left AS a JOIN join_right AS b ON a.key = b.rank ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank, c.enabled FROM join_left AS a JOIN join_right AS b ON a.key = b.key INNER JOIN join_third AS c ON b.key = c.key WHERE c.enabled ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank, c.enabled FROM join_left AS a JOIN join_right AS b ON a.key = b.key JOIN join_third AS c ON a.key = c.key WHERE c.enabled ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank, c.enabled FROM join_left AS a, join_right AS b JOIN join_third AS c ON b.key = c.key WHERE a.key = b.key AND c.enabled ORDER BY a.id, b.rank',
    'SELECT a.id, b.rank, c.enabled FROM join_left AS a JOIN join_right AS b ON a.key = b.key, join_third AS c WHERE b.key = c.key AND c.enabled ORDER BY a.id, b.rank',
    'SELECT a.id, b.id FROM join_left AS a JOIN join_left AS b ON a.key = b.key ORDER BY a.id, b.id',
    'SELECT a.id FROM join_left AS a JOIN join_empty AS e ON missing = e.key',
    'SELECT * FROM join_empty AS e JOIN join_left AS a ON 1',
    'SELECT * FROM join_empty AS e, join_left AS a JOIN join_right AS b ON 1',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON 1',
    "SELECT * FROM join_left AS a JOIN join_right AS b ON 'invalid'",
    "SELECT * FROM join_left AS a JOIN join_right AS b ON 'true'::text",
    'SELECT * FROM join_left AS a JOIN join_right AS b ON key = b.key',
    'SELECT key FROM join_left AS a JOIN join_right AS b ON a.key = b.key',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON missing = b.key',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON a.key = c.key',
    'SELECT * FROM join_left AS a, join_right AS b JOIN join_third AS c ON a.key = c.key',
    'SELECT * FROM join_left AS a JOIN join_right AS b ON join_left.key = b.key',
    'SELECT * FROM join_left AS a JOIN join_right AS a ON true',
    'SELECT * FROM join_left AS a, join_right AS a JOIN join_third AS c ON true',
    'DROP TABLE join_empty',
    'DROP TABLE join_third',
    'DROP TABLE join_right',
    'DROP TABLE join_left',
]

SCRIPTS = [
    '''CREATE TABLE join_tx_left (n int);
CREATE TABLE join_tx_right (n int);
INSERT INTO join_tx_left VALUES (1);
INSERT INTO join_tx_right VALUES (1);
BEGIN;
INSERT INTO join_tx_right VALUES (1);
SELECT a.n, b.n FROM join_tx_left AS a JOIN join_tx_right AS b ON a.n = b.n;
ROLLBACK;
SELECT a.n, b.n FROM join_tx_left AS a JOIN join_tx_right AS b ON a.n = b.n;
BEGIN;
INSERT INTO join_tx_right VALUES (1);
SELECT a.n FROM join_tx_left AS a JOIN join_tx_right AS b ON 1;
COMMIT;
SELECT a.n, b.n FROM join_tx_left AS a JOIN join_tx_right AS b ON a.n = b.n;
DROP TABLE join_tx_left;
DROP TABLE join_tx_right;
''',
    '\\t off\n'
    'CREATE TABLE join_header_left (left_id int, left_text text);\n'
    'CREATE TABLE join_header_right (right_id bigint, right_flag bool);\n'
    'SELECT * FROM join_header_left AS a JOIN join_header_right AS b ON a.left_id = b.right_id;\n'
    'SELECT b.*, a.* FROM join_header_left AS a JOIN join_header_right AS b ON a.left_id = b.right_id;\n'
    'DROP TABLE join_header_left;\n'
    'DROP TABLE join_header_right;\n',
]
