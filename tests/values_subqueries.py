"""Compare scalar VALUES subqueries with PostgreSQL."""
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
            check("CREATE TABLE items(a int)")
            check("INSERT INTO items VALUES(3),(1)")
            check("VALUES ((SELECT 1)),((SELECT 2)),(3)")
            check("SELECT (SELECT 5),i FROM (VALUES((SELECT 9)),((SELECT 7))) v(i) ORDER BY i")
            check("VALUES ((SELECT a FROM items WHERE a=9))")
            check("VALUES ((SELECT a FROM items))","21000")
            check("SELECT * FROM items,(VALUES((SELECT i FROM (VALUES (9),(1),((SELECT 10))) q(i) "
                  "ORDER BY i LIMIT 1))) v(i) WHERE a=i")
        check("VALUES ((SELECT a FROM items ORDER BY a LIMIT 1)),((SELECT 8))")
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
            print(layout, len(actual), 'scalar VALUES subquery observations matched PostgreSQL')
