"""Compare hash probes, rechecks, maintenance and recovery with PostgreSQL."""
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
            errors = [e['fields']['M'] for e in result if e['tag'] == 'E' and code != '23505']
            records.append((sql, rows(result), errors))

        check('SET enable_seqscan = off')
        check('SET enable_bitmapscan = off')
        if not restart:
            check('CREATE TABLE records (id int, k int, note text, f float8, n name)')
            check('INSERT INTO records(id,k) SELECT i,i FROM generate_series(1,2000) i')
            check('CREATE INDEX bad ON records USING hash (id text_ops)', '42804')
            check('CREATE INDEX bad ON records USING hash (id no_ops)', '42704')
            check('CREATE INDEX bad ON records USING hash (id) WITH (fillfactor=9)', '22023')
            check('CREATE INDEX lookup ON records USING hash (k pg_catalog.int4_ops) WITH (fillfactor=60)')
            check('CREATE INDEX subset ON records USING hash (id) WHERE id = 42')
            check('CREATE INDEX notes ON records USING hash (note text_ops)')
            check('CREATE INDEX floats ON records USING hash (f float8_ops)')
            check('CREATE INDEX names ON records USING hash (n name_ops)')
            # These strings have identical FNV-1a hashes. Equality needs a heap recheck.
            check("INSERT INTO records VALUES (42,9,'costarring','-0','red'),"
                  "(43,9,'liquid',0,'blue'),(44,9,NULL,'NaN','red')")
            check('UPDATE records SET k=9 WHERE id=10')
            check('DELETE FROM records WHERE id=9')
            check('BEGIN')
            check('ALTER INDEX lookup SET (fillfactor=10)')
            check('REINDEX INDEX lookup')
            check("SELECT pg_get_indexdef('lookup'::regclass)")
            check('UPDATE records SET k=20 WHERE id=10')
            check('SELECT id FROM records WHERE k=9 ORDER BY id')
            check('ROLLBACK')
            check('CREATE TABLE uniq (i int, x float8)')
            check('CREATE UNIQUE INDEX ux ON uniq (abs(x))')
            check('CREATE UNIQUE INDEX ui ON uniq ((i + 1))')
            check('INSERT INTO uniq VALUES (1,1.5)')
        check('INSERT INTO uniq VALUES (2,-1.5)', '23505')
        check('INSERT INTO uniq VALUES (1,2.5)', '23505')
        check('INSERT INTO uniq VALUES (2147483647,0)', '22003')
        check("SELECT pg_get_indexdef('lookup'::regclass)")
        check("SELECT pg_get_indexdef('subset'::regclass)")
        check("SELECT pg_get_indexdef('ux'::regclass)")
        check("SELECT pg_get_indexdef('ui'::regclass)")
        check('EXPLAIN (COSTS OFF) SELECT id FROM records WHERE k=9')
        check('EXPLAIN (COSTS OFF) SELECT k FROM records WHERE id=42')
        check("EXPLAIN (COSTS OFF) SELECT id FROM records WHERE note='liquid'")
        check("EXPLAIN (COSTS OFF) SELECT id FROM records WHERE n='red'")
        check("EXPLAIN (COSTS OFF) SELECT id FROM records WHERE f='NaN'")
        check('SELECT id FROM records WHERE k=9 ORDER BY id')
        check('SELECT k FROM records WHERE id=42 ORDER BY k')
        check('SELECT k FROM records WHERE id=41 ORDER BY k')
        check("SELECT id FROM records WHERE note='liquid'")
        check("SELECT id FROM records WHERE n='red' ORDER BY id")
        check("SELECT id FROM records WHERE f='NaN'")
        check("SELECT id FROM records WHERE f='0' ORDER BY id")
        check('ALTER INDEX lookup SET (fillfactor=30)')
        check('REINDEX INDEX lookup')
        check('SELECT id FROM records WHERE k=9 ORDER BY id')
        check('SET enable_bitmapscan=on')
        check("EXPLAIN (COSTS OFF) SELECT count(*) FROM records WHERE n='red'")
        check("SELECT count(*) FROM records WHERE n='red'")
        check("SELECT count(*) FROM records WHERE note='liquid'")
        check("SELECT count(*) FROM records WHERE note='costarring'")
        disjunction = "SELECT count(*) FROM records WHERE n='red' OR n='blue'"
        check("EXPLAIN (COSTS OFF) " + disjunction)
        check(disjunction)
        check("SELECT count(*) FROM records WHERE note='liquid' OR note='absent'")
        check("SELECT count(*) FROM records WHERE note='costarring' OR note='liquid'")
        check("SELECT count(*) FROM records WHERE n='red' OR n='red'")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-hash-') as temp:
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
            print(layout, len(actual), 'hash index observations matched PostgreSQL')
