"""Compare target seriess with PostgreSQL."""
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
        check("SELECT generate_series(1,2),generate_series(7,10)")
        check("SELECT generate_series(1,3),generate_series(NULL::int,5)")
        check("SELECT generate_series(1,3),unnest(ARRAY[7,8])")
        check("SELECT generate_series(1,2),generate_series(10,4,-2) AS g ORDER BY g")
        check("SELECT k, generate_series(1,k) AS g FROM steps ORDER BY k,g DESC")
        check("SELECT k, generate_series(1,2) AS g FROM steps WHERE k > 1")
        check("SELECT k, generate_series(1,2) FROM steps LIMIT 3")
        check("SELECT k, generate_series(1,2,0) FROM steps WHERE false")
        check("SELECT k, generate_series(1,2,0) FROM steps","22023")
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
            print(layout, len(actual), 'target series observations matched PostgreSQL')
