"""Compare partitioned UNIQUE constraints with PostgreSQL."""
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

        scan = "SELECT tableoid::regclass,* FROM items ORDER BY a"
        update = " ON CONFLICT(a) DO UPDATE SET b=excluded.b"
        if not restart:
            check("CREATE TABLE bad(a int,b text UNIQUE) PARTITION BY LIST(a)", "0A000")
            check("CREATE TABLE items(a int UNIQUE,b char) PARTITION BY RANGE(a)")
            check("CREATE TABLE leaf PARTITION OF items (b UNIQUE) FOR VALUES FROM (1) TO (3)")
            check("INSERT INTO items VALUES(1,'a') ON CONFLICT DO NOTHING")
            check("INSERT INTO items VALUES(1,'c') ON CONFLICT(a) DO NOTHING")
            check("INSERT INTO items VALUES(1,'b')" + update)
            check("INSERT INTO leaf VALUES(1,'z') ON CONFLICT(a) DO NOTHING")
            check("INSERT INTO leaf VALUES(1,'b')" + update)
            check("INSERT INTO items VALUES(2,'b') ON CONFLICT(b) DO UPDATE SET a=excluded.a", "42P10")
            check("INSERT INTO items VALUES(2,'b') ON CONFLICT DO NOTHING")
            check("INSERT INTO items VALUES(2,'b') ON CONFLICT(a) DO NOTHING", "23505")
            check("INSERT INTO leaf VALUES(2,'b') ON CONFLICT(b) DO UPDATE SET a=excluded.a")
            check(scan)
            check("CREATE TABLE branch PARTITION OF items FOR VALUES FROM (3) TO (4) PARTITION BY LIST(a)")
            check("CREATE TABLE tip PARTITION OF branch FOR VALUES IN (3)")
            check("INSERT INTO items VALUES(3,'a')" + update)
            check("INSERT INTO items VALUES(2,'d'),(3,'e')" + update + " RETURNING *")
        check(scan)
        check("SELECT pg_partition_root('tip_a_key'::regclass)")
        if restart:
            check("INSERT INTO items VALUES(3,'x')" + update + " RETURNING *")
            check("INSERT INTO items VALUES(3,'x')", "23505")
            check(scan)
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
            print(layout, len(actual), 'partitioned UNIQUE observations matched PostgreSQL')
