"""Exercise native partition routing and keys before and after recovery."""
import tempfile
from pathlib import Path

from storage import Server
from table_sampling import run
from transaction_timeout_reference import reference


def populate(port):
    for sql in (
        'CREATE TABLE ids (k int PRIMARY KEY) PARTITION BY RANGE (k)',
        'CREATE TABLE cold PARTITION OF ids FOR VALUES FROM (-10) TO (0)',
        'CREATE TABLE hot PARTITION OF ids FOR VALUES FROM (0) TO (100) PARTITION BY RANGE (k)',
        'CREATE TABLE recent PARTITION OF hot FOR VALUES FROM (0) TO (20)',
        'CREATE TABLE other PARTITION OF hot DEFAULT',
        'INSERT INTO ids VALUES (-3),(0),(19),(20),(33)',
        'CREATE TABLE events (id int PRIMARY KEY, k int REFERENCES ids(k) ON DELETE CASCADE) PARTITION BY RANGE (id)',
        'CREATE TABLE first_batch PARTITION OF events FOR VALUES FROM (0) TO (10)',
        'CREATE TABLE more PARTITION OF events DEFAULT',
        'INSERT INTO events VALUES (1,-3),(7,20),(11,0),(12,33)',
        'CREATE TABLE tags (k int REFERENCES ids)',
        'INSERT INTO tags VALUES (19),(20)',
        'CREATE TABLE labels (k int PRIMARY KEY)',
        'INSERT INTO labels VALUES (3),(5),(7)',
        'CREATE TABLE flags (k int REFERENCES labels) PARTITION BY RANGE (k)',
        'CREATE TABLE active_flags PARTITION OF flags FOR VALUES FROM (0) TO (10) PARTITION BY RANGE (k)',
        'CREATE TABLE early_flags PARTITION OF active_flags FOR VALUES FROM (0) TO (5)',
        'CREATE TABLE late_flags PARTITION OF active_flags DEFAULT',
        'INSERT INTO flags VALUES (3),(5),(7)',
    ):
        run(port, sql)


def observe(port):
    answers = {}
    for sql in (
        'INSERT INTO ids VALUES (10),(20)',
        'INSERT INTO ids VALUES (1),(100)',
        'INSERT INTO events VALUES (2,19),(4,77)',
        'INSERT INTO events VALUES (1,33)',
        'INSERT INTO tags VALUES (90)',
        'CREATE TABLE bad PARTITION OF hot FOR VALUES FROM (20) TO (25)',
        'CREATE TABLE bad PARTITION OF hot DEFAULT',
        'CREATE TABLE bad (a int PRIMARY KEY, b int) PARTITION BY RANGE (b)',
        'DROP TABLE ids',
        'DELETE FROM labels WHERE k=5',
        'INSERT INTO flags VALUES (4)',
    ):
        answers[sql] = run(port, sql, True)
    for sql in (
        'SELECT k FROM ids ORDER BY k',
        'SELECT k FROM recent ORDER BY k',
        'SELECT k FROM other ORDER BY k',
        'SELECT * FROM events ORDER BY id',
        'SELECT k FROM tags ORDER BY k',
        'SELECT k FROM late_flags ORDER BY k',
        "SELECT relid::regclass, level FROM pg_partition_tree('ids_pkey') ORDER BY level, relid",
    ):
        answers[sql] = run(port, sql)
    return answers


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='partition-keys-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            populate(pg.port)
            expected = observe(pg.port)
        finally:
            pg.kill()
        for create in (True, False):
            native = Server(root / 'native', root)
            try:
                if create:
                    populate(native.port)
                actual = observe(native.port)
                for query, rows in expected.items():
                    assert rows == actual[query], (query, rows, actual[query])
                if not create:
                    run(native.port, 'DROP TABLE ids, events, tags, labels, flags')
                    populate(native.port)
            finally:
                native.kill()
        print(len(expected), 'partition checks matched PostgreSQL before and after restart')
