"""Check local sequences and primary key dependencies on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((code, events[-1]['status']))
            else:
                results.append(frames(events))

        check("CREATE TEMP TABLE items(id serial CONSTRAINT item_pk PRIMARY KEY, name text UNIQUE NOT NULL)")
        check("INSERT INTO items(name) VALUES ('a'),('b')")
        check("SELECT id + 0, upper(name) FROM items GROUP BY id ORDER BY id")
        check("INSERT INTO items(name) VALUES ('b')", "23505")
        check("INSERT INTO items(name) VALUES ('c')")
        check("ALTER TABLE items DROP CONSTRAINT item_pk RESTRICT")
        check("SELECT id, name FROM items GROUP BY id", "42803")
        check("ALTER TABLE items ADD PRIMARY KEY (id)")
        check("SELECT id + 0, upper(name) FROM items GROUP BY id ORDER BY id")
        check("DROP TABLE items")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'temporary key checks matched PostgreSQL')
