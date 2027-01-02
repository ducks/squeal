"""Compare partition SQL function with PostgreSQL."""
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
            check("CREATE FUNCTION fixed(n int) RETURNS SETOF int AS $$ SELECT 17; $$ LANGUAGE SQL IMMUTABLE")
            check("CREATE FUNCTION doubled(int) RETURNS SETOF int AS $$ SELECT $1 * 2; $$ LANGUAGE SQL IMMUTABLE STRICT")
            check("CREATE FUNCTION jitter(n int) RETURNS int AS $$ SELECT n + random()::int; $$ LANGUAGE SQL")
        check("SELECT fixed(NULL)")
        check("SELECT * FROM fixed(3)")
        check("SELECT doubled(-6)")
        check("SELECT doubled(NULL)")
        check("SELECT jitter(10) IN (10, 11)")
        if restart:
            check("DROP FUNCTION fixed(int)")
            check("DROP FUNCTION doubled(int)")
            check("DROP FUNCTION jitter(int)")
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
            print(layout, len(actual), 'partition SQL function observations matched PostgreSQL')
