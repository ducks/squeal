"""Compare series contexts with PostgreSQL."""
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
            details = [tuple(e['fields'].get(k) for k in 'MHP') for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        for sql in ("SELECT min(generate_series(1,2))",
                    "SELECT min(generate_series(1,2)) OVER ()",
                    "SELECT coalesce(generate_series(2,4),0)",
                    "SELECT CASE WHEN true THEN generate_series(1,2) ELSE 0 END",
                    "SELECT * FROM int4mul(generate_series(1,2),10)",
                    "SELECT * FROM generate_series(1,generate_series(1,3))",
                    "SELECT 1 LIMIT generate_series(1,2)",
                    "SELECT 1 OFFSET generate_series(1,2)"):
            check(sql,"0A000")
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
            print(layout, len(actual), 'series context observations matched PostgreSQL')
