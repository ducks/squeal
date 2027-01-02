"""Compare partition expression with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE FUNCTION many(n int) RETURNS SETOF int AS $$ SELECT 17; $$ LANGUAGE SQL IMMUTABLE")
            check("CREATE FUNCTION fixed() RETURNS int AS $$ SELECT 7; $$ LANGUAGE SQL IMMUTABLE")
            check("CREATE FUNCTION noisy(n int) RETURNS int AS $$ SELECT n + random()::int; $$ LANGUAGE SQL")
        for key, code in [
            ("many(x)", "0A000"),
            ("(sum(x))", "42803"),
            ("(avg(y) OVER (PARTITION BY x))", "42P20"),
            ("(x IN (SELECT 1))", "0A000"),
            ("(51)", "42P17"),
            ("fixed()", "42P17"),
            ("((x, y))", "42P16"),
            ("x, ('literal')", "42P16"),
            ("noisy(y)", "42P17"),
        ]:
            check(f"CREATE TABLE bad(x int, y int) PARTITION BY RANGE ({key})", code)
        check("CREATE TABLE valid(x int) PARTITION BY LIST ((x))")
        check("DROP TABLE valid")
        if restart:
            check("DROP FUNCTION fixed()")
            check("DROP FUNCTION many(int)")
            check("DROP FUNCTION noisy(int)")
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
            print(layout, len(actual), 'partition expression observations matched PostgreSQL')
