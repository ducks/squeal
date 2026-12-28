"""Check leader and worker index classification, compaction and recovery."""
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
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        check('SHOW min_parallel_index_scan_size')
        # PostgreSQL retains extra pages after delete and refill. Check the
        # original threshold after bulk build and a higher one after restart.
        threshold = '192kB' if restart else '128kB'
        check(f"SET min_parallel_index_scan_size = '{threshold}'")
        check("SELECT current_setting('min_parallel_index_scan_size')")
        check('SET max_parallel_maintenance_workers = 4')
        check('SHOW max_parallel_maintenance_workers')
        if not restart:
            check("CREATE TABLE items (id int) WITH (autovacuum_enabled=off)")
            check("INSERT INTO items SELECT i FROM generate_series(1,10000) i")
            check("CREATE INDEX left_keys ON items (id)")
            check("CREATE INDEX right_keys ON items (id)")
            check("CREATE INDEX fixed_key ON items ((17))")
        check("SELECT pg_get_indexdef('fixed_key'::regclass)")
        check("SELECT pg_relation_size('left_keys') > pg_relation_size('fixed_key'::regclass)")
        check("""SELECT relname, pg_relation_size(oid) >=
                 pg_size_bytes(current_setting('min_parallel_index_scan_size'))
                 FROM pg_class WHERE relname IN ('left_keys','right_keys','fixed_key')
                 ORDER BY relname""")
        check("SELECT id FROM items WHERE id>=9997 ORDER BY id DESC")
        check('VACUUM (PARALLEL 3, INDEX_CLEANUP ON) items')
        check("SELECT count(*) FROM items WHERE id>=9997")
        check("DELETE FROM items")
        check("VACUUM (PARALLEL 4, INDEX_CLEANUP ON) items")
        check("INSERT INTO items SELECT i FROM generate_series(1,10000) i")
        check("SELECT id FROM items WHERE id<5 ORDER BY id")
        check("VACUUM (PARALLEL 0) items")
        check('BEGIN')
        check("SET LOCAL min_parallel_index_scan_size = 16")
        check("SHOW min_parallel_index_scan_size")
        check("VACUUM (PARALLEL 2) items", '25001')
        check('ROLLBACK')
        check('RESET max_parallel_maintenance_workers')
        check('RESET min_parallel_index_scan_size')
        check('SHOW min_parallel_index_scan_size')
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-parallel-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'parallel maintenance observations matched PostgreSQL')
