"""Compare consecutive integer LIST bounds with PostgreSQL."""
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
            check("CREATE TABLE items(a int UNIQUE,b text) PARTITION BY LIST(a)")
            check("CREATE TABLE low PARTITION OF items(b UNIQUE) FOR VALUES IN (1,2,3)")
            check("CREATE TABLE overlap PARTITION OF items FOR VALUES IN (3,4)", "42P17")
            check("CREATE TABLE high PARTITION OF items DEFAULT")
            check("INSERT INTO items VALUES(1,'first'),(2,'second'),(3,'third'),(4,'other')")
            check("INSERT INTO items VALUES(2,'changed') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("INSERT INTO low VALUES (4,'invalid')","23514")
            check("INSERT INTO high VALUES (3,'invalid')","23514")
            check("CREATE TABLE occupied PARTITION OF items FOR VALUES IN(4,5)","23514")
        check("SELECT tableoid::regclass,* FROM items ORDER BY a")
        check("SELECT pg_get_partition_constraintdef('low'::regclass)")
        check("SELECT pg_get_partition_constraintdef('high'::regclass)")
        if restart:
            check("INSERT INTO items VALUES(2,'skip') ON CONFLICT(a) DO NOTHING")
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
            print(layout, len(actual), 'integer LIST bounds observations matched PostgreSQL')
