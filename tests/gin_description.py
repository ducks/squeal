"""Check GIN array key metadata and index options."""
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
            check("CREATE TABLE samples(a int[], b text[])")
            check("CREATE INDEX grouped ON samples USING gin (a,b) WITH (fastupdate=on,gin_pending_list_limit=128)")
            check("CREATE INDEX separate ON samples USING gin (b)")
            check("CREATE INDEX fixed ON samples USING gin (a) WITH (fastupdate=off)")
        for name in ["grouped", "separate", "fixed"]:
            check(f"SELECT pg_get_indexdef('{name}'::regclass),reloptions FROM pg_class WHERE relname='{name}'")
        for name in ["samples", "grouped", "separate", "fixed"]:
            check(f"SELECT attname,atttypid,attstorage FROM pg_attribute WHERE attrelid='{name}'::regclass AND attnum>0 ORDER BY attnum")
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
            print(layout, len(actual), 'GIN description observations matched PostgreSQL')
