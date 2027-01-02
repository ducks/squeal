"""Check ALTER COLUMN compression."""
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
            check("CREATE TABLE settings(k varchar)")
            check("ALTER TABLE settings ALTER COLUMN k SET COMPRESSION missing", "22023")
            check("ALTER TABLE settings ALTER COLUMN k SET COMPRESSION pglz")
            check("ALTER TABLE settings ALTER COLUMN k SET STORAGE plain")
        meta = "SELECT attcompression,attstorage FROM pg_attribute WHERE attrelid='settings'::regclass AND attnum=1"
        check(meta)
        check("ALTER TABLE settings ALTER k SET COMPRESSION default")
        check(meta)
        check("ALTER TABLE settings ALTER k SET COMPRESSION pglz")
        check("ALTER MATERIALIZED VIEW missing_view ALTER k SET COMPRESSION pglz","42P01")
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
            print(layout, len(actual), 'alter compression observations matched PostgreSQL')
