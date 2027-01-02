"""Check PL/pgSQL EXECUTE with discarded output."""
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
            check("CREATE FUNCTION touch_id() RETURNS bool IMMUTABLE LANGUAGE plpgsql "
                  "AS $$ BEGIN EXECUTE 'SELECT txid_current()'; RETURN true; END; $$")
            check("CREATE FUNCTION eval_throw() RETURNS int LANGUAGE plpgsql "
                  "AS $$ BEGIN EXECUTE 'SELECT 1/0'; RETURN 1; END; $$")
        check("BEGIN")
        check("SELECT txid_current_if_assigned() IS NULL")
        check("SELECT touch_id()")
        check("SELECT txid_current_if_assigned() IS NOT NULL")
        check("ROLLBACK")
        check("SELECT eval_throw()", "22012")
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
            print(layout, len(actual), 'discarded SELECT observations matched PostgreSQL')
