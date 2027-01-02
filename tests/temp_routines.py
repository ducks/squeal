"""Check temporary routine actions."""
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

        check("CREATE FUNCTION public.who() RETURNS text AS $$SELECT 'public'::text$$ LANGUAGE SQL")
        check("CREATE FUNCTION pg_temp.who() RETURNS text AS $$SELECT 'temporary'::text$$ LANGUAGE SQL")
        check("SELECT who()")
        check("SELECT pg_temp.who()")
        with closing(NamedClient(port)) as peer:
            assert rows(query(peer, "SELECT who()")) == rows(query(client, "SELECT who()"))
            assert error_code(query(peer, "SELECT pg_temp.who()")) in ("42883", "3F000")
        check("SET search_path = pg_temp, public")
        check("SELECT who()")
        check("SELECT pg_temp.who()")
        check("BEGIN")
        check("DROP FUNCTION pg_temp.who()")
        check("ROLLBACK")
        check("SELECT pg_temp.who()")
        check("DROP FUNCTION pg_temp.who()")
        check("SELECT who()")
        check("DROP FUNCTION public.who()")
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
            print(layout, len(actual), 'temporary routine observations matched PostgreSQL')
