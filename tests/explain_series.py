"""Compare real integer series plans and their results to PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def compare(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for event in events if event['tag'] == 'T' for c in event['columns']]
            tags = [event['command'] for event in events if event['tag'] == 'C']
            results.append((sql, columns, rows(events), tags))

        def check(body):
            compare('EXPLAIN (COSTS OFF) SELECT ' + body)
            compare('SELECT ' + body)

        check('* FROM generate_series(1,3)')
        check('g FROM generate_series(1,5) g WHERE g > 2')
        check('i FROM generate_series(1,3) i ORDER BY 1 DESC')
        check('i+1 FROM generate_series(1,10) i WHERE i>3 AND i<9 ORDER BY 1')
        check('DISTINCT i FROM generate_series(1,10) i ORDER BY 1')
        check('DISTINCT i % 3 FROM generate_series(1,10) i ORDER BY 1')
        # The unfiltered product exceeds Squeal's join cap. Pushdown keeps four pairs.
        compare('SELECT i,j FROM generate_series(1,150) i, generate_series(1,100) j '
                'WHERE i<=2 AND j<=2 ORDER BY i,j')
        check('i,j FROM generate_series(1,5) i, generate_series(1,2) j '
              'WHERE j>1 AND i<=4 ORDER BY j DESC,i')
        for a, b, c in [(2, 3, 4), (10, 10, 5), (10, 10, 10)]:
            check(f"DISTINCT (x || '/' || y)::pg_lsn f FROM generate_series(1,{a}) x, "
                  f"generate_series(1,{b}) y, generate_series(1,{c}) z ORDER BY f")
        check("DISTINCT (a || '/' || b)::pg_lsn addr FROM generate_series(1,10) a, "
              "generate_series(1,10) b, generate_series(1,5) c "
              "WHERE a<=10 AND b>0 AND b<=10 ORDER BY addr")
        compare('EXPLAIN (COSTS OFF) SELECT DISTINCT i FROM generate_series(1,9) i')
        compare('SET enable_hashagg = off')
        check('DISTINCT i % 7 FROM generate_series(0,9999) i')
        check('DISTINCT i FROM generate_series(9,1,-1) i')
        check('DISTINCT i % 3, i % 5 FROM generate_series(0,49) i')
        compare('RESET enable_hashagg')
        compare('EXPLAIN (COSTS OFF) SELECT DISTINCT i % 7 FROM generate_series(0,9999) i')
        compare('EXPLAIN (COSTS OFF) SELECT * FROM generate_series(1,1000000)')
        if native:
            for sql in ['EXPLAIN SELECT 1', 'EXPLAIN (COSTS OFF) SELECT 1',
                        'EXPLAIN (COSTS OFF) SELECT count(*) FROM generate_series(1,3)',
                        'EXPLAIN ANALYZE SELECT * FROM generate_series(1,3)',
                        'EXPLAIN (COSTS OFF) SELECT i FROM generate_series(1,2) i, '
                        'generate_series(1,3) j WHERE i=j']:
                events = query(client, sql)
                assert error_code(events) == '0A000', (sql, events)
            for sql in ['SELECT * FROM generate_series(1,1000000)',
                        'SELECT DISTINCT i FROM generate_series(1,101) i, generate_series(1,100) j']:
                assert error_code(query(client, sql)) == '54000', sql
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-explain-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'series plans and results matched PostgreSQL')
