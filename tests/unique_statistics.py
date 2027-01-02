"""Check unique expression statistics targets."""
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
            check("CREATE TABLE targets(k int, s text)")
            check("CREATE UNIQUE INDEX target_key ON targets (k,(1)) INCLUDE(s)")
            check("ALTER INDEX target_key ALTER COLUMN 2 SET STATISTICS 200")
            check("ALTER INDEX target_key ALTER COLUMN 1 SET STATISTICS 123","0A000")
            check("ALTER INDEX target_key ALTER COLUMN 3 SET STATISTICS 123","0A000")
            check("ALTER INDEX target_key ALTER COLUMN 4 SET STATISTICS 123","42703")
        stats = "SELECT attnum,attstattarget FROM pg_attribute WHERE attrelid='target_key'::regclass ORDER BY attnum"
        check(stats)
        check("ALTER INDEX target_key ALTER COLUMN 2 SET STATISTICS -1")
        check(stats)
        check("ALTER INDEX target_key ALTER COLUMN 2 SET STATISTICS 42")
        check("REINDEX TABLE CONCURRENTLY targets")
        check(stats)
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
            print(layout, len(actual), 'unique statistics observations matched PostgreSQL')
