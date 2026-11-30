"""INSERT preparation and atomic execution against real PostgreSQL."""

QUERIES = [
    'CREATE TABLE write_compare (n int, label text, flag bool)',
    "INSERT INTO write_compare VALUES (1, 'one', true), (2, 'two', false)",
    'INSERT INTO write_compare VALUES (3)',
    "INSERT INTO write_compare (label, n) VALUES ('four', 4)",
    'INSERT INTO write_compare (n, label) VALUES (5, true), (6, 42)',
    'SELECT * FROM write_compare ORDER BY n',
    "INSERT INTO write_compare (n) VALUES ('bad'::text::int), (missing)",
    "INSERT INTO write_compare (n) VALUES (7), ('bad'::text::int)",
    'SELECT * FROM write_compare ORDER BY n',
    'INSERT INTO write_compare (n) VALUES (2147483648::bigint)',
    'INSERT INTO write_compare (n) VALUES (true)',
    "INSERT INTO write_compare (n) VALUES ('8'::text)",
    'INSERT INTO write_compare (flag) VALUES (1)',
    'SELECT * FROM write_compare ORDER BY n',
    'DROP TABLE write_compare',
]

SCRIPTS = []
