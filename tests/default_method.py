"""Check default method."""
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
            check("CREATE ACCESS METHOD altstore TYPE TABLE HANDLER heap_tableam_handler")
            check("SET default_table_access_method TO altstore")
            check("SHOW default_table_access_method")
            check("CREATE TABLE source(a int)")
            check("INSERT INTO source VALUES(4)")
            check("CREATE MATERIALIZED VIEW sample AS SELECT * FROM source")
            check("CREATE TABLE copied AS SELECT * FROM source")
            check("CREATE TABLE root(a int) PARTITION BY list(a)")
            check("CREATE TABLE leaf PARTITION OF root FOR VALUES IN (1)")
            check("CREATE TABLE custom(a int) USING heap")
            check("BEGIN")
            check("SET LOCAL default_table_access_method TO heap")
            check("SHOW default_table_access_method")
            check("SAVEPOINT marker")
            check("SET default_table_access_method TO altstore")
            check("ROLLBACK TO marker")
            check("SHOW default_table_access_method")
            check("COMMIT")
            check("SHOW default_table_access_method")
            check("ALTER TABLE custom SET ACCESS METHOD DEFAULT")
            check("RESET default_table_access_method")
            check("SHOW default_table_access_method")
        check("SELECT c.relname, a.amname FROM pg_class c LEFT JOIN pg_am a ON c.relam=a.oid WHERE c.relname IN ('source','sample','copied','root','leaf','custom') ORDER BY 1")
        check("SELECT * FROM sample")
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
            print(layout, len(actual), 'default method observations matched PostgreSQL')
