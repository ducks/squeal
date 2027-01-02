"""Check temporary operator actions."""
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

        ddl = "CREATE OPERATOR pg_temp.@@ (LEFTARG=int4, RIGHTARG=int4, PROCEDURE=int4mi)"
        check("BEGIN")
        check(ddl)
        check("SELECT 9 OPERATOR(pg_temp.@@) 5")
        check("PREPARE TRANSACTION 'touch_operator'", "0A000")
        check(ddl)
        check("SELECT 0 OPERATOR(pg_temp.@@) 7")
        check("SELECT 21 OPERATOR(pg_temp.@@) NULL::int")
        check("DROP OPERATOR pg_temp.@@ (int4, int4)")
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
            print(layout, len(actual), 'temporary operator observations matched PostgreSQL')
