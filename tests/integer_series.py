"""Probe integer generate_series sources against PostgreSQL 18.7."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '22023']
            results.append((sql, fields, rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for args in ['1,5', '3,1', '-2,2,2', '6,0,-3', '0,6,-3', 'NULL,3', '1,NULL,0',
                     '2147483646,2147483647,2', '9223372036854775806,9223372036854775807',
                     '(-9223372036854775808)::bigint,-9223372036854775807,-1']:
            check(f'SELECT * FROM generate_series({args})')
        check('SELECT * FROM generate_series(1,2,0)', '22023')
        check('SELECT i, i.i FROM generate_series(1,3) i ORDER BY 1 DESC')
        check('SELECT g.x FROM pg_catalog.generate_series(1,5,2) AS g(x)')
        check('SELECT DISTINCT i,j FROM generate_series(1,10) i, generate_series(1,10) j, '
              'generate_series(1,5) k WHERE i<=10 AND j>0 AND j<=10 ORDER BY i,j')
        check('SELECT count(*) FROM generate_series(1,10000)')
        if native:
            assert error_code(query(client, 'SELECT * FROM generate_series(1,10001)')) == '54000'
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-series-') as temp:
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
        print(len(expected), 'integer series observations matched PostgreSQL')


if __name__ == '__main__':
    main()
