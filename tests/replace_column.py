"""Compare paired column changes with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(a int UNIQUE,b char) PARTITION BY LIST(a)")
            check("CREATE TABLE low PARTITION OF items(b UNIQUE) FOR VALUES IN (1,2)")
            check("CREATE TABLE high(b char,a int UNIQUE)")
            check("ALTER TABLE items ATTACH PARTITION high FOR VALUES IN (3)")
            check("INSERT INTO items VALUES(1,'a'),(3,'b')")
            check("ALTER TABLE items DROP b,ADD a int","42701")
            check("SELECT * FROM items ORDER BY a")
            check("ALTER TABLE items DROP b, ADD b char")
            check("SELECT * FROM items ORDER BY a")
            check("CREATE TABLE extra PARTITION OF items FOR VALUES IN(4)")
            check("TRUNCATE items")
            check("INSERT INTO items VALUES(1,'a'),(2,'a'),(3,'a'),(4,'a') ON CONFLICT(a) DO UPDATE SET b=excluded.b")
            check("INSERT INTO items VALUES(3,'b'),(4,'c') ON CONFLICT(a) DO UPDATE SET b=excluded.b WHERE items.b='a' RETURNING *")
        check("SELECT * FROM items ORDER BY a")
        check("SELECT pg_partition_root('high_a_key'::regclass)")
        if restart:
            check("INSERT INTO items VALUES(1,'x') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("DROP TABLE items")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'paired column change observations matched PostgreSQL')
