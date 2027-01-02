"""Compare row subquery membership with PostgreSQL."""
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
            check("CREATE TABLE items(a int,b int)")
            check("INSERT INTO items VALUES(1,1),(1,2),(2,1),(3,NULL),(NULL,4)")
            check("SELECT * FROM items WHERE (a,b) IN (VALUES(1,1),(2,1),(1,1)) ORDER BY a")
            check("SELECT * FROM items WHERE (a,b) NOT IN (VALUES(1,1),(2,1)) ORDER BY a,b")
            check("SELECT (1,2) IN (SELECT a,b FROM items)")
            check("SELECT (1,7) IN (SELECT a,b FROM items)")
            check("SELECT (3,7) IN (SELECT a,b FROM items)")
            check("SELECT (NULL,4) NOT IN (SELECT a,b FROM items WHERE a=9)")
            check("SELECT (1,2) IN (VALUES (1,NULL::int),(2,2))")
            check("SELECT (1,2) NOT IN (VALUES (NULL::int,1),(2,2))")
            check("SELECT (1,2) IN (SELECT a FROM items)", "42601")
            check("SELECT 1 IN (VALUES (1,2))", "42601")
        check("SELECT * FROM items WHERE (a,b) IN (VALUES (1,2),(3,4))")
        if restart:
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
            print(layout, len(actual), 'row membership observations matched PostgreSQL')
