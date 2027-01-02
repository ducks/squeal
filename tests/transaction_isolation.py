"""Compare transaction isolation with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, events[-1]['status'], rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(key int PRIMARY KEY,data int)")
            for n, mode in enumerate(("read committed", "read uncommitted", "repeatable read", "serializable")):
                check("BEGIN TRANSACTION ISOLATION LEVEL " + mode)
                check("SHOW transaction_isolation")
                check("SHOW TRANSACTION ISOLATION LEVEL")
                check("SELECT current_setting('transaction_isolation')")
                check(f"INSERT INTO items VALUES({n},1),({n},2) ON CONFLICT DO NOTHING")
                check("SAVEPOINT before_error")
                check(f"INSERT INTO items VALUES({n},2),({n},3) ON CONFLICT(key) DO UPDATE SET data=excluded.data", "21000")
                check("ROLLBACK TO before_error")
                check("SHOW transaction_isolation")
                check("COMMIT")
                check("SHOW transaction_isolation")
                check("START TRANSACTION ISOLATION LEVEL " + mode)
                check("SHOW transaction_isolation")
                check("INSERT INTO items VALUES(77,8)")
                check("ROLLBACK")
                check("SHOW transaction_isolation")
        check("SELECT * FROM items ORDER BY key")
        if restart:
            check("DROP TABLE items")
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
            print(layout, len(actual), 'transaction isolation observations matched PostgreSQL')
