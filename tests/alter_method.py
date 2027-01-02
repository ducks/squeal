"""Check alter method."""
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
            check("CREATE TABLE source(a int)")
            check("INSERT INTO source VALUES(42)")
            check("CREATE TABLE root(a int) PARTITION BY hash(a)")
            check("CREATE MATERIALIZED VIEW sample USING heap AS SELECT * FROM source")
            check("ALTER TABLE root SET ACCESS METHOD heap")
            check("ALTER TABLE source SET ACCESS METHOD DEFAULT")
            check("ALTER MATERIALIZED VIEW sample SET ACCESS METHOD heap")
            check("ALTER TABLE source SET ACCESS METHOD DEFAULT, SET ACCESS METHOD heap")
            check("ALTER TABLE root SET ACCESS METHOD DEFAULT, SET ACCESS METHOD heap","0A000")
        check("SELECT * FROM sample")
        check("SELECT relname,relam FROM pg_class WHERE relname IN ('source','sample','root') ORDER BY relname")
        if restart:
            check("ALTER TABLE root SET ACCESS METHOD DEFAULT")
            check("SELECT relam FROM pg_class WHERE relname='root'")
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
            print(layout, len(actual), 'alter method observations matched PostgreSQL')
