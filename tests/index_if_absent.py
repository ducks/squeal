"""Compare conditional index creation and relation identity through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '42P17'], notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE indexed_entries (a int,b int)")
            check("INSERT INTO indexed_entries VALUES (1,1),(2,1)")
            check("CREATE INDEX IF NOT EXISTS entries_a ON indexed_entries (a)")
            check("CREATE INDEX IF NOT EXISTS ON indexed_entries (a)", "42601")
        check("CREATE INDEX IF NOT EXISTS entries_a ON indexed_entries (b)")
        check("CREATE UNIQUE INDEX IF NOT EXISTS entries_a ON indexed_entries (b)")
        check("CREATE INDEX CONCURRENTLY IF NOT EXISTS entries_a ON indexed_entries (b)")
        check("CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS entries_a ON indexed_entries (b)")
        check("SET client_min_messages=warning")
        check("CREATE INDEX CONCURRENTLY IF NOT EXISTS entries_a ON indexed_entries (b)")
        check("RESET client_min_messages")
        check("CREATE INDEX IF NOT EXISTS indexed_entries ON indexed_entries (a)")
        check("CREATE INDEX entries_a ON indexed_entries (b)", "42P07")
        check("CREATE INDEX IF NOT EXISTS entries_a ON absent_target (b)", "42P01")
        check("CREATE INDEX IF NOT EXISTS entries_a ON indexed_entries (missing)", "42703")
        check("BEGIN")
        check("CREATE INDEX IF NOT EXISTS entries_b ON indexed_entries (b)")
        check("CREATE INDEX IF NOT EXISTS entries_b ON indexed_entries (a)")
        check("ROLLBACK")
        check("SELECT relname,relkind FROM pg_class WHERE relname IN ('entries_a','entries_b','indexed_entries') ORDER BY relname")
        check("SELECT indkey,indisunique FROM pg_index WHERE indexrelid='entries_a'::regclass")
        if restart:
            check("DROP INDEX entries_a")
            check("CREATE UNIQUE INDEX IF NOT EXISTS entries_a ON indexed_entries (a)")
            check("INSERT INTO indexed_entries VALUES (1,3)", "23505")
            check("DROP TABLE indexed_entries")
    return records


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
            print(layout, len(actual), 'conditional index observations matched PostgreSQL')
