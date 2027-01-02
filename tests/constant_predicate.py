"""Check partial index function capture."""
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

        if not restart:
            check("CREATE TABLE samples(k int)")
            check("INSERT INTO samples VALUES (1),(2)")
            check("CREATE FUNCTION accept_rows() RETURNS bool IMMUTABLE LANGUAGE plpgsql "
                  "AS $$ BEGIN RETURN true; END; $$")
            check("CREATE FUNCTION reject_rows() RETURNS bool IMMUTABLE LANGUAGE SQL AS $$ SELECT false $$")
            check("CREATE FUNCTION unsure() RETURNS bool STABLE LANGUAGE plpgsql "
                  "AS $$ BEGIN RETURN true; END; $$")
            check("CREATE INDEX active ON samples(k) WHERE unsure()", "42P17")
            check("CREATE INDEX CONCURRENTLY active ON samples(k) WHERE accept_rows()")
            check("CREATE INDEX inactive ON samples(k) WHERE reject_rows()")
        check("INSERT INTO samples VALUES (4)")
        check("SELECT k FROM samples ORDER BY k")
        if restart:
            check("DROP INDEX active")
            check("DROP FUNCTION accept_rows()")
            check("DROP INDEX inactive")
            check("DROP FUNCTION reject_rows()")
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
            print(layout, len(actual), 'constant predicate observations matched PostgreSQL')
