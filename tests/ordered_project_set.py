"""Compare ordered project sets with PostgreSQL."""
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
            check("CREATE TABLE levels(k int, n int)")
            check("INSERT INTO levels VALUES (3,8),(1,10),(2,9)")
            check("CREATE INDEX levels_key ON levels(k)")
        check("SET enable_seqscan = off")
        check("SELECT k,generate_series(1,n) FROM levels ORDER BY k LIMIT 4")
        check("SELECT k,generate_series(1,n) FROM levels ORDER BY k DESC OFFSET 6 LIMIT 4")
        check("SELECT k,generate_series(1,n) FROM levels ORDER BY n LIMIT 3")
        check("SELECT k,generate_series(1,n) FROM levels ORDER BY n DESC OFFSET 9 LIMIT 3")
        check("SELECT k,generate_series(1,n,3-k) FROM levels ORDER BY k LIMIT 1")
        check("SELECT k,generate_series(1,n,3-k) FROM levels ORDER BY k DESC LIMIT 1","22023")
        if restart:
            check("DROP TABLE levels")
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
            print(layout, len(actual), 'ordered project set observations matched PostgreSQL')
