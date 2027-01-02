"""Check temporary path actions."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        check("CREATE TABLE public.overlap(n int)")
        check("INSERT INTO public.overlap VALUES (10)")
        check("CREATE TEMP TABLE overlap(n int)")
        check("INSERT INTO overlap VALUES (20)")
        check("SELECT * FROM overlap")
        check("SET search_path = pg_temp, public")
        check("SHOW search_path")
        check("SELECT * FROM overlap")
        check("CREATE TABLE local_only(n int)")
        check("INSERT INTO local_only VALUES (1)")
        check("SELECT * FROM pg_temp.local_only")
        check("SET search_path = public, pg_temp")
        check("SHOW search_path")
        check("SELECT * FROM overlap")
        check("INSERT INTO overlap VALUES (12)")
        check("SELECT * FROM public.overlap ORDER BY n")
        check("SELECT * FROM pg_temp.overlap")
        check("SELECT * FROM local_only")
        check("BEGIN")
        check("DROP TABLE overlap")
        check("SELECT * FROM overlap")
        check("ROLLBACK")
        check("SELECT * FROM overlap ORDER BY n")
        check("RESET search_path")
        check("SELECT * FROM overlap")
        check("DROP TABLE public.overlap")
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
            print(layout, len(actual), 'temporary path observations matched PostgreSQL')
