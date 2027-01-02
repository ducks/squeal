"""Compare integer VALUES functions with PostgreSQL."""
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
            check("CREATE FUNCTION numbers(int) RETURNS SETOF int AS 'VALUES(7),(3),($1),(1)' LANGUAGE SQL IMMUTABLE")
            check("CREATE FUNCTION strict_values(int) RETURNS SETOF int AS 'VALUES($1+2),($1*3)' LANGUAGE SQL STRICT")
            check("SELECT numbers(10)")
            check("SELECT numbers(-2) ORDER BY 1")
            check("SELECT numbers(5) AS n ORDER BY n DESC LIMIT 2")
            check("SELECT * FROM numbers(9)")
            check("SELECT * FROM strict_values(4) AS vals(n) ORDER BY n")
            check("SELECT strict_values(NULL)")
            check("SELECT numbers(NULL)")
        check("SELECT numbers(2) ORDER BY 1")
        check("SELECT strict_values(-3)")
        if restart:
            check("DROP FUNCTION numbers(int)")
            check("DROP FUNCTION strict_values(int)")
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
            print(layout, len(actual), 'integer VALUES function observations matched PostgreSQL')
