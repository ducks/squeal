"""Compare exact numeric multiplication and search weights with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import random
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        check('SELECT NULL::numeric * 0.00, 0.0 * NULL::numeric')
        check('SELECT -0.000 * 1.00, 0.2 * 0.50, -2.3 * -0.040, 99.0 * 99.0')
        check("SELECT '1e4095'::numeric * 1::numeric, '1e-4094'::numeric * 1::numeric")
        check('SELECT 1.2::numeric(3,2) * 5.6::numeric(5,3), (1.20 * 0.85)::numeric(3,2)')
        check('SELECT 9007199254740993.0 * 2.00, 10.2 * -1.04 * 30.00')
        check('CREATE TABLE weights(id int, priority numeric(4,2), archived boolean, closed boolean)')
        check('INSERT INTO weights VALUES (1,1.5,true,false),(2,0.5,false,true),'
              '(3,1.0,false,false),(4,NULL,true,true)')
        check('SELECT priority * CASE WHEN archived THEN 0.85 WHEN closed THEN 0.9 ELSE 1.0 END '
              'AS weight FROM weights ORDER BY id')
        rng = random.Random(170)
        for _ in range(32):
            a, b = [f'{rng.randrange(-10**60, 10**60)}e{rng.randrange(-80,40)}' for _ in range(2)]
            check(f"SELECT '{a}'::numeric * '{b}'::numeric")
        sql = 'SELECT $1::numeric * 0.85 AS product'
        for value in (b'1.10', b'-.0000002', b'0.00', b'99999999999999.9999', None):
            for target in (0, 1):
                results.append((value, target, _conversation(client, sql, 1700, value, 0, target)))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-numeric-product-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'numeric product observations matched PostgreSQL')
