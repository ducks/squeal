"""Compare TRUNCATE and CHECKPOINT with PostgreSQL and recover both WAL layouts."""
from contextlib import closing
from pathlib import Path
import struct
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            tags = [e['command'] for e in events if e['tag'] == 'C']
            records.append((sql, code, tags, rows(events)))

        if not restart:
            check("CHECKPOINT")
            check("CREATE TYPE flavor AS ENUM ('a', 'b', 'c')")
            check("CREATE TABLE items (id serial PRIMARY KEY, k flavor)")
            check("CREATE INDEX items_hash ON items USING hash (k)")
            check("INSERT INTO items (k) VALUES ('a'),('b')")
            check("ANALYZE items")
            check("TRUNCATE TABLE items, missing", "42P01")
            check("BEGIN")
            check("TRUNCATE items")
            check("SELECT * FROM items WHERE k = 'a'")
            check("ROLLBACK")
            check("SELECT * FROM items ORDER BY id")
            check("CREATE TABLE links (ref int)")
            check("ALTER TABLE links ADD CONSTRAINT linked FOREIGN KEY (ref) REFERENCES items(id)")
            check("TRUNCATE items", "0A000")
            check("INSERT INTO links VALUES (2)")
            check("TRUNCATE TABLE public.items, links CONTINUE IDENTITY RESTRICT")
            check("SELECT reltuples FROM pg_class WHERE relname='items'")
            check("INSERT INTO items (k) VALUES ('c') RETURNING id")
            check("SELECT * FROM items WHERE k = 'a'")
            check("SELECT * FROM items WHERE k = 'c'")
            check("CREATE TABLE parent (x int)")
            check("CREATE TABLE child () INHERITS (parent)")
            check("INSERT INTO child VALUES (1)")
            check("TRUNCATE parent")
            check("SELECT * FROM child")
            check("CREATE TEMP TABLE scratch (k int)")
            check("INSERT INTO scratch VALUES (2)")
            check("TRUNCATE scratch")
            check("SELECT * FROM scratch")
            check("BEGIN")
            check("TRUNCATE items, links")
            check("CHECKPOINT")
            check("ROLLBACK")
        check("SELECT * FROM items ORDER BY id")
        check("SELECT * FROM links")
        check("SELECT * FROM child")
    return records


def main():
    with tempfile.TemporaryDirectory() as root:
        base = Path(root)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            directory = base / layout
            db = Server(directory, base, checkpoint=1000, layout=layout)
            try:
                actual = observe(db.port)
                for a, b in zip(actual, expected, strict=True):
                    assert a == b, (a, b)
                snapshot, = directory.glob('db-*/checkpoint')
                assert snapshot.stat().st_size > 40
                if layout == 'append':
                    assert snapshot.with_name('wal').stat().st_size == 40
                else:
                    with snapshot.with_name('wal').open('rb') as wal:
                        wal.seek(40)
                        base_seq, last_seq, end = struct.unpack('!QQQ', wal.read(24))
                        assert base_seq == last_seq and end == 96
            finally:
                db.kill()
            db = Server(directory, base, checkpoint=1000, layout=layout)
            try:
                restored = observe(db.port, True)
                assert restored == expected[-len(restored):], restored
            finally:
                db.kill()
            print(layout, len(actual), 'comparisons and checkpoint recovery passed')


if __name__ == '__main__':
    main()
