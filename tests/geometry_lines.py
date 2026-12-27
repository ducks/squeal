"""Compare geometric construction, proportional line equality and diagnostics."""
from contextlib import closing
from pathlib import Path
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((sql, code))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        check("SELECT point(1,2), pg_catalog.point(-4,3.25), point('NaN', 'Infinity')")
        check("SELECT point(-1::int2, 3::int8), point(-1.25::real, 42.0::numeric(3,1))")
        check("SELECT point(NULL,42), lseg(NULL,point(1,2)), line(point(0,0),NULL)")
        check("SELECT lseg(point(1,2),point(1,2)), lseg('(3,4)', '(1,2)')")
        check("SELECT line(point(0,0),point(1,1)), line('(1,2)', '(1,5)'), line('3,1', '4,1')")
        check("SELECT point(true,1)", '42883')
        check("SELECT line(point(1,2),point(1,2))", '22023')
        check("SELECT line(point(1,2),point(1.00000001,2))", '22023')
        check("SELECT '(1,2),(1,2)'::line", '22P02')
        check("SELECT 'point'::regproc", '42725')
        check("SELECT 'lseg'::regproc", '42725')
        check("SELECT 'line'::regproc::oid, 1440::regproc, 993::regproc, 1492::regproc")
        for a, b in [
            ('1,2,3', '2,4,6'), ('1,2,3', '-1,-2,-3'), ('0,-1,3', '0,2,-6'),
            ('1,0,5', '-2,0,10'), ('0,3,0', '0,1,0'), ('2,4,1', '1,2,3'),
            ('1,1,0', '1,1,0.0000009'), ('1,1,0', '1,1,0.0000011'),
            ('NaN,1,2', 'NaN,1,2'), ('NaN,1,2', 'NaN,1,2.00000001'),
            ('Infinity,1,2', 'Infinity,1,2'),
        ]:
            check(f"SELECT '{{{a}}}'::line = '{{{b}}}', line_eq('{{{a}}}', '{{{b}}}')")
        check("SELECT NULL::line = '{0,1,2}'::line")
        check("CREATE TABLE coords (x int, y int)")
        check("INSERT INTO coords VALUES (1,4),(2,5),(3,4)")
        check("SELECT line(point(x,y),point(0,0)), lseg(point(x,y),point(0,0)) "
              "FROM coords WHERE line(point(x,y), point(0,0)) = '{-8,2,0}' ORDER BY x")
        for sql, value in [('SELECT point($1,2)', b'-5.625'),
                           ('SELECT line($1,point(2,1))', b'(3,1)'),
                           ('SELECT lseg($1,point(2,1))', b'(5,10)')]:
            results.append(_conversation(client, sql, 0, value, 0, 0))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-lines-') as tmp:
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
        print(len(expected), 'geometric constructor and line observations matched PostgreSQL')
