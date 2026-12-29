"""Compare numeric aggregate rows, result types and wire behavior with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events), code))

        functions = ['sum', 'avg', 'min', 'max', 'variance', 'var_samp', 'var_pop',
                     'stddev', 'stddev_samp', 'stddev_pop']
        totals = ','.join(f'{name}(v)' for name in functions)
        check('CREATE TABLE amounts (k int, v numeric(210,10))')
        check(f'SELECT {totals} FROM amounts')
        check("INSERT INTO amounts VALUES (1,0),(1,0),(1,-34338492.215397047),(1,4.31),"
              "(1,7799461.4119),(2,16397.038491),(2,93901.57763026),(2,-83028485),"
              "(2,74881),(2,-24926804.045047420),(3,NULL)")
        check(f'SELECT {totals} FROM amounts')
        check(f'SELECT k+0 AS key, {totals} FROM amounts GROUP BY k ORDER BY key')
        check('SELECT sum(v) FILTER (WHERE k=1), avg(v) FILTER (WHERE false), '
              'variance(v) FILTER (WHERE k=2), stddev_pop(v) FILTER (WHERE v<0) FROM amounts')
        check('SELECT coalesce(variance(v),0) FROM amounts WHERE false')
        for values in [
            ['NULL'], ['1.000'], ['1.0', '1.00'], ['10.00', '10.0'], ['1.25', '2', '-3.5'],
            ['1.23', '0.0045', '1.2301', 'NULL'], ['0', '10000000000'],
            ['NaN'], ['Infinity'], ['-Infinity'], ['NaN','5'], ['Infinity', '-Infinity'],
            ['Infinity', 'Infinity'], ['23', '-Infinity'], ['Infinity', 'NaN', '-Infinity'],
        ]:
            source = ','.join(f"('{v}'::numeric)" if v != 'NULL' else '(NULL::numeric)' for v in values)
            check(f'SELECT {totals} FROM (VALUES {source}) t(v)')
        check('SELECT stddev(i), variance(i), stddev_pop(i), var_pop(i) FROM generate_series(1,5) i')
        check('SELECT variance(9e3000+i), stddev(9e3000+i) FROM generate_series(1,5) i')
        check('SELECT trim_scale(variance(v)*1e1000) FROM '
              '(VALUES (3e-500),(-3e-500),(4e-500-1e-2000),(-4e-500+1e-2000),(0::numeric)) t(v)')
        check('SELECT sum(9999::numeric),sum((-9999)::numeric) FROM generate_series(1,100000)')
        check('SELECT variance(NULL::numeric)')
        check('SELECT sum(9e4095) FROM generate_series(1,2)')
        check('SELECT sum(9e131071) FROM generate_series(1,2)', '22003')
        check('SELECT variance(9e131071+i) FROM generate_series(1,5) i')
        check('SELECT trim_scale(variance(v)*1e1000) FROM '
              '(VALUES (3e-500),(-3e-500),(4e-500-1e-16383),(-4e-500+1e-16383),(0::numeric)) t(v)')
        check('SELECT stddev(true)', '42883')
        check('SELECT sum(variance(v)) FROM amounts', '42803')
        sql = 'SELECT sum($1::numeric),avg($1::numeric),var_pop($1::numeric) FROM amounts'
        for target in (0, 1):
            results.append((sql, _conversation(client, sql, 1700, b'19.250', 0, target)))
        if native:
            for sql in ['SELECT sum(1.5) FROM generate_series(1,100001)',
                        'SELECT sum(1e1000) FROM generate_series(1,10000)']:
                assert error_code(query(client, sql)) == '54000', sql
            assert error_code(query(client, 'SELECT variance(1::float8)')) == '0A000'
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-numeric-aggregates-') as temp:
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
        print(len(expected), 'numeric aggregate observations matched PostgreSQL')


if __name__ == '__main__':
    main()
