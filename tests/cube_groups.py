"""Compare cube groupings with PostgreSQL."""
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
        check("SET enable_hashagg TO off")
        src = " FROM (VALUES ('p',2),('p',1),('z',1)) t(a,b)"
        check("SELECT a,b,count(*),sum(b)" + src + " GROUP BY CUBE(a,b)")
        check("SELECT a,b,generate_series(1,2) g,count(*)" + src + " GROUP BY CUBE(a,b)")
        check("SELECT a,b,generate_series(1,2) g,count(*)" + src + " GROUP BY CUBE(a,b,g)")
        check("SELECT a,b,generate_series(1,2) g,count(*)" + src + " GROUP BY CUBE(a,b,g) ORDER BY g")
        check("SELECT k,count(*),sum(k) FROM steps WHERE false GROUP BY CUBE(k)")
        check("SELECT k,count(*) FROM (VALUES (NULL),(2),(NULL)) t(k) GROUP BY CUBE(k)")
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
            print(layout, len(actual), 'cube grouping observations matched PostgreSQL')
