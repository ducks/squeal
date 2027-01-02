"""Compare conflict heap scans with PostgreSQL."""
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

        update = " ON CONFLICT(a) DO UPDATE SET b=excluded.b"
        if not restart:
            check("CREATE TABLE items(a int PRIMARY KEY,b int)")
            check("CREATE TABLE extra(c text) INHERITS(items)")
            check("CREATE UNIQUE INDEX extra_a ON extra(a)")
            check("INSERT INTO items VALUES(1,1),(2,2),(3,3)")
            check("INSERT INTO extra VALUES(1,11,'one'),(2,22,'two')")
            check("INSERT INTO extra VALUES(1,111,'unused')" + update)
            check("SELECT * FROM extra")
            check("INSERT INTO items VALUES(2,22)" + update)
            check("SELECT tableoid::regclass,* FROM items")
            check("INSERT INTO items VALUES(2,222),(1,111),(2,2222)" + update,"21000")
            check("INSERT INTO items VALUES(4,4),(3,33),(4,44)" + update,"21000")
            check("INSERT INTO items VALUES(2,5),(1,6),(3,7)" + update + " RETURNING *")
        check("SELECT tableoid::regclass,* FROM items")
        check("SELECT ctid,* FROM extra")
        if restart:
            check("INSERT INTO items VALUES(2,3),(1,4)" + update)
            check("SELECT tableoid::regclass,* FROM items")
            check("DROP TABLE extra")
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
            print(layout, len(actual), 'conflict heap observations matched PostgreSQL')
