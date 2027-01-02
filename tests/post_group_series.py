"""Compare post-group seriess with PostgreSQL."""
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
            check("CREATE TABLE steps(k int)")
            check("INSERT INTO steps VALUES (1),(2),(3)")
        check("SELECT generate_series(1,2) g,count(*) FROM steps ORDER BY 1")
        check("SELECT k,unnest(ARRAY[1,1,2]),count(*) FROM steps GROUP BY k ORDER BY 1,2")
        check("SELECT k,generate_series(1,k),min(k),max(k) FROM steps GROUP BY k ORDER BY 1,2")
        check("SELECT count(*),generate_series(1,2) FROM steps WHERE false")
        check("SELECT count(*),generate_series(1,2) FROM steps WHERE k=2")
        check("SELECT k,generate_series(1,2),count(*) FROM steps WHERE k=2 GROUP BY 1 HAVING count(*)>0 ORDER BY 2")
        check("SELECT generate_series(1,k),count(*) FROM steps", "42803")
        if restart:
            check("DROP TABLE steps")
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
            print(layout, len(actual), 'post-group series observations matched PostgreSQL')
