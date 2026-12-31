"""Compare arithmetic over input row numbers, CTE scans and outer aggregation."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observed(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            columns = [(c['name'], c['oid'], c['modifier']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            records.append((sql, columns, rows(events), code))

        check('SELECT (row_number() OVER ()) - 1.0')
        check('SELECT 9 + row_number() OVER () * 2 AS shifted, '
              'row_number() OVER () - row_number() OVER () AS diff FROM generate_series(1, 5)')
        check('SELECT n, row_number() OVER ()::numeric / 4 AS pct '
              'FROM generate_series(1, 7) n WHERE n > 2 ORDER BY n DESC LIMIT 2 OFFSET 1')
        check('SELECT row_number() OVER () / 0', '22012')
        check('SELECT 1 WHERE row_number() OVER () = 1', '42P20')
        check('SELECT max(row_number() OVER ()) FROM generate_series(1, 3)', '42803')
        check('WITH a AS (SELECT n FROM generate_series(1,9) n ORDER BY n DESC LIMIT 5), '
              'b AS (SELECT row_number() OVER () + 10 AS position, t.n FROM a t WHERE n < 9), '
              'c AS (SELECT n, position FROM b ORDER BY position DESC) SELECT * FROM c')
        check('WITH x AS (SELECT random() val FROM generate_series(1, 128) ORDER BY 1), '
              'y AS (SELECT val, val AS repeated FROM x) SELECT count(*) FROM y WHERE val <> repeated')
        for size in (0, 1, 125):
            for value in ('v / 128.0', 'v::float8 / 128'):
                cte = f'''WITH xs AS (
                    SELECT {value} AS measure FROM generate_series(1, {size}) v ORDER BY 1
                ), ranked AS (
                    SELECT (row_number() OVER ()) - 1.0 AS offset_value, measure FROM xs
                )'''
                for cdf in ('measure', '(1 + erf(measure / sqrt(2))) / 2'):
                    check(f'''{cte} SELECT max(abs({cdf} - offset_value / 125))
                              < 1.94::float8 / sqrt(125) FROM ranked''')
        for threshold in ('1.95', '0.01'):
            check(f"""WITH observations AS (
                         SELECT x / 1000.0 AS fraction FROM generate_series(1, 1000) x ORDER BY 1
                      ), frequencies AS (
                         SELECT (row_number() OVER ()) - 1.0 AS idx, fraction FROM observations
                      )
                      SELECT max(abs(idx/1000 - fraction)) < {threshold}::float8 / sqrt(1000)
                      FROM frequencies""")
        if native:
            for sql in [
                'WITH a AS (SELECT 1), b AS (SELECT 2) SELECT * FROM b',
                'WITH a AS (SELECT 1), b AS (SELECT * FROM a) SELECT * FROM a, b',
                'SELECT row_number() OVER () + 1, row_number() OVER (ORDER BY x) FROM generate_series(1,3) x',
            ]:
                assert error_code(query(client, sql)) == '0A000', sql
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-window-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observed(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'data', root)
        try:
            actual = observed(server.port, True)
        finally:
            server.kill()
        for pg, native in zip(expected, actual, strict=True):
            assert pg == native, (pg, native)
        print(len(expected), 'window arithmetic and CTE observations matched PostgreSQL')


if __name__ == '__main__':
    main()
