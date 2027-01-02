"""Check temporary lock actions."""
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

        locks = ("SELECT relname,mode,granted FROM pg_locks l, pg_class c WHERE l.relation=c.oid "
                 "AND relname LIKE 'locking_%' ORDER BY relname,mode")
        check("CREATE TEMP TABLE locking_example(k int)")
        check("BEGIN")
        check("LOCK TABLE pg_temp.locking_example IN ACCESS SHARE MODE")
        check(locks)
        check("SAVEPOINT before_stronger")
        check("LOCK locking_example IN ACCESS EXCLUSIVE MODE")
        check(locks)
        check("ROLLBACK TO before_stronger")
        check(locks)
        check("COMMIT")
        check("BEGIN")
        check("LOCK locking_example IN ACCESS EXCLUSIVE MODE")
        check("PREPARE TRANSACTION 'using_temporary'", "0A000")
        check("SELECT * FROM locking_example")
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
            print(layout, len(actual), 'temporary lock observations matched PostgreSQL')
