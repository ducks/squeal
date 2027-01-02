"""Compare lateral VALUES stars with PostgreSQL."""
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
            check("CREATE TABLE emptyrow()")
            check("INSERT INTO emptyrow DEFAULT VALUES")
            check("SELECT * FROM emptyrow n,LATERAL(VALUES(n.*)) v")
            check("SELECT * FROM emptyrow n,LATERAL(VALUES(n.*,3),(n.*,4)) v")
            check("CREATE TABLE items(a int,b text)")
            check("INSERT INTO items VALUES(1,'a'),(2,'b')")
            check("SELECT * FROM items t,LATERAL(VALUES(t.*),(t.*)) v ORDER BY a")
            check("SELECT * FROM items t,LATERAL(VALUES(z.*)) v", "42P01")
        check("SELECT v.x,v.y FROM items t,LATERAL(VALUES(t.*)) v(x,y) ORDER BY x")
        if restart:
            check("DROP TABLE items")
            check("DROP TABLE emptyrow")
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
            print(layout, len(actual), 'lateral VALUES star observations matched PostgreSQL')
