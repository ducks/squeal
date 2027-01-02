"""Check transaction preparation actions."""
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

        check("CREATE TABLE permanent(n int)")
        check("CREATE TEMP TABLE stage(n int)")
        check("INSERT INTO stage VALUES (42)")
        for action in ["SELECT * FROM stage", "INSERT INTO stage VALUES (28)",
                       "DROP TABLE stage", "CREATE TEMP TABLE added(v int)",
                       "CREATE TEMP SEQUENCE seq"]:
            check("BEGIN")
            check("INSERT INTO permanent VALUES (54)")
            check(action)
            check("PREPARE TRANSACTION 'session_work'", "0A000")
            check("SELECT * FROM stage")
            check("SELECT * FROM permanent")
        check("BEGIN")
        check("INSERT INTO permanent VALUES (23)")
        check("PREPARE TRANSACTION 'unavailable'", "55000")
        check("SELECT * FROM permanent")
        check("BEGIN")
        check("SELECT * FROM never_existed", "42P01")
        check("PREPARE TRANSACTION 'already_failed'")
        check("DROP TABLE permanent")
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
            print(layout, len(actual), 'transaction preparation observations matched PostgreSQL')
