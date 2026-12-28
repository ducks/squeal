"""Compare multi-index masks, low-memory rechecks, vacuum and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        if not restart:
            check('CREATE TABLE masks (a int, b int, t text) WITH (autovacuum_enabled=false)')
            check("INSERT INTO masks SELECT i%71, i%73, 'abc' FROM generate_series(1,44000) i")
            check('CREATE INDEX mask_a ON masks (a)')
            check('CREATE INDEX mask_b ON masks (b)')
        check("SELECT reloptions FROM pg_class WHERE relname='masks'")
        check('SHOW work_mem')
        check('SET enable_indexscan = off')
        check('SET enable_seqscan = off')
        check('SET work_mem = 63', '22023')
        check('SET work_mem = 64')
        check('SHOW work_mem')
        for setting in ['64kB', '1MB']:
            check(f"SET work_mem = '{setting}'")
            for op in ['OR', 'AND']:
                check(f'SELECT count(*) FROM masks WHERE a=3 {op} b=1')
            check('SELECT count(*) FROM masks WHERE a<3 OR b>70')
            check('SELECT count(*) FROM masks WHERE a=3 OR a=3')
            check('SELECT count(*) FROM masks WHERE a=80 AND b=90')
        check('EXPLAIN (COSTS OFF) SELECT count(*) FROM masks WHERE a=3 OR b=1')
        check('VACUUM (FREEZE) masks')
        check('SELECT count(*) FROM masks WHERE a=3 AND b=1')
        check('SET work_mem = 64')
        check('SELECT count(*) FROM masks WHERE a=3 OR b=1')
        check("INSERT INTO masks VALUES (3,1,NULL),(3,0,'x'),(NULL,1,'y'),(NULL,NULL,NULL)")
        check('SELECT count(*) FROM masks WHERE a=3 OR b=1')
        check('SELECT count(*) FROM masks WHERE a=3 AND b=1')
        check('RESET work_mem')
        check('SHOW work_mem')
        check('BEGIN')
        check("INSERT INTO masks SELECT i,i,'x' FROM generate_series(1,1111) i")
        check('SELECT count(*) FROM masks')
        check('ROLLBACK')
        check('SELECT count(*) FROM masks')
        if native:
            result = query(client, "INSERT INTO masks SELECT i,i,'x' FROM generate_series(1,100001) i")
            assert error_code(result) == '54000', result
        check('SELECT count(*) FROM masks')
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-bitmap-') as temp:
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
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'bitmap observations matched PostgreSQL')
