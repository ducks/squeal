"""Check concurrent index transaction identity."""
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
            check("CREATE TABLE samples(a int)")
            check("INSERT INTO samples VALUES (3),(4)")
            check("CREATE FUNCTION choose_rows() RETURNS bool IMMUTABLE LANGUAGE plpgsql "
                  "AS $$ BEGIN EXECUTE 'SELECT txid_current()'; RETURN true; END; $$")
            check("CREATE INDEX CONCURRENTLY picked ON samples(a) WHERE choose_rows()")
        check("SELECT txid_current_if_assigned() IS NULL")
        check("SELECT indisvalid,indisready FROM pg_index WHERE indexrelid='picked'::regclass")
        check("INSERT INTO samples VALUES (2)")
        check("SELECT a FROM samples ORDER BY a")
        if restart:
            check("DROP INDEX picked")
            check("DROP FUNCTION choose_rows()")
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
            print(layout, len(actual), 'index build identity observations matched PostgreSQL')
