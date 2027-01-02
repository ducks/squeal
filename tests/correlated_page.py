"""Compare correlated paginations with PostgreSQL."""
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
            check("CREATE TABLE offsets (amount int)")
            check("INSERT INTO offsets VALUES (0),(1),(3),(6)")
        check("SELECT amount,(SELECT n FROM generate_series(3,6) n ORDER BY n LIMIT 1 OFFSET amount) FROM offsets ORDER BY amount")
        check("SELECT amount,(SELECT n FROM (VALUES(1)) a,(SELECT n FROM generate_series(3,6) n ORDER BY n DESC LIMIT 1 OFFSET amount) b) FROM offsets ORDER BY amount")
        check("SELECT (SELECT n FROM (SELECT n FROM generate_series(3,5) n ORDER BY n LIMIT s) b) FROM generate_series(0,1) s")
        check("SELECT (SELECT n FROM (SELECT n FROM generate_series(3,5) n ORDER BY n LIMIT s) b) FROM generate_series(1,2) s","21000")
        check("SELECT (SELECT n FROM generate_series(1,3) n LIMIT 1 OFFSET n) FROM generate_series(1,2) n","42P10")
        if restart:
            check("DROP TABLE offsets")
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
            print(layout, len(actual), 'correlated pagination observations matched PostgreSQL')
