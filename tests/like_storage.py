"""Check LIKE storage."""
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
            check("CREATE TABLE material(k text, v text)")
            check("ALTER TABLE material ALTER COLUMN k SET STORAGE MAIN")
            check("ALTER TABLE material ALTER COLUMN v SET STORAGE EXTERNAL")
            check("CREATE TABLE copied(id int,LIKE material INCLUDING STORAGE)")
            check("CREATE TABLE skipped(LIKE material INCLUDING ALL EXCLUDING STORAGE)")
            check("CREATE TABLE full_copy(LIKE material INCLUDING ALL)")
            check("DROP TABLE material")
        for table in ["copied","skipped","full_copy"]:
            check(f"SELECT attname,attstorage FROM pg_attribute WHERE attrelid='{table}'::regclass AND attnum>0 ORDER BY attnum")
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
            print(layout, len(actual), 'LIKE storage observations matched PostgreSQL')
