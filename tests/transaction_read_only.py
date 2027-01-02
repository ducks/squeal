"""Compare read-only transactions with PostgreSQL."""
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
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE save_data(n integer)")
            check("SELECT lo_create(42)")
        check("SHOW transaction_read_only")
        check("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        check("SHOW transaction_read_only")
        check("SELECT current_setting('transaction_read_only')")
        check("SELECT lo_open(42,262144)")
        check("SAVEPOINT a")
        check("SELECT lo_open(42,131072)","25006")
        check("ROLLBACK TO a")
        check("SELECT lo_close(0)")
        check("COMMIT")
        for command in ("SELECT lo_unlink(42)", "SELECT lo_creat(1)", "SELECT lo_create(12)", "SELECT lo_put(42,0,'a')", "SELECT lowrite(45,'x')", "SELECT lo_from_bytea(0,'abc')", "SELECT lo_truncate(0,1)", "SELECT lo_truncate64(0,1)", "INSERT INTO save_data VALUES (1)", "DELETE FROM save_data", "CREATE TABLE nope(i int)"):
            check("START TRANSACTION READ ONLY")
            check(command,"25006")
            check("ROLLBACK")
        check("BEGIN READ WRITE")
        check("INSERT INTO save_data VALUES (2)")
        check("ROLLBACK")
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
            print(layout, len(actual), 'read-only transaction observations matched PostgreSQL')
