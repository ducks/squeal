"""Check circle properties, area comparisons and distance against PostgreSQL."""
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

        check("SELECT radius('1,2,3'), diameter('0,0,NaN'), pg_catalog.area('1,2,3'::circle), "
              "center('(-3,4),5'::circle)")
        check("SELECT center(NULL::circle), radius(NULL), diameter(NULL), area(NULL::circle)")
        check("SELECT NULL::circle <-> '1,2,3', '1,2,3'::circle = NULL")
        check("SELECT area('1,2,3')", '42725')
        check("SELECT center('1,2,3')", '42725')
        check("SELECT circle_center('(-2,4),3'), pg_catalog.circle_center(NULL::circle)")
        check("SELECT 'circle_center'::regproc::oid, 1472::regproc")
        check("SELECT circle_center('((1,2),(3,4))'::box)", '42883')
        check("SELECT radius(42)", '42883')
        check("SELECT 1468::regproc, 1543::regproc, 'radius'::regproc::oid, 'diameter'::regproc::oid")
        check("SELECT 'center'::regproc", '42725')
        check("SELECT 'area'::regproc", '42725')
        check("SELECT diameter('0,0,1e308')", '22003')
        check("SELECT area('0,0,1e-200'::circle)", '22003')
        check("SELECT area('0,0,1e200'::circle)", '22003')
        check("SELECT '1e308,0,1'::circle <-> '-1e308,1,2'::circle", '22003')
        check("SELECT '0,0,1e308'::circle <-> '0,0,1e308'::circle", '22003')
        for left, right in [
            ('0,0,1', '3,4,1'), ('1,2,3', '1,2,0'), ('0,0,1', '3,4,4'),
            ('1,0,1', '0,1,1.00000001'), ('1,0,1', '0,1,1.000001'),
            ('0,0,NaN', '3,5,0'), ('NaN,0,1', '1,Infinity,2'),
            ('3,4,Infinity', '0,0,Infinity'), ('0,0,0', '1e300,1e300,0'),
        ]:
            lhs, rhs = f"'{left}'::circle", f"'{right}'::circle"
            check("SELECT " + ','.join(f"{lhs} {op} {rhs}" for op in
                                      ['=', '<>', '!=', '<', '<=', '>', '>=', '<->']))
            check("SELECT " + ','.join(f"circle_{name}({lhs},{rhs})" for name in
                                      ['eq', 'ne', 'lt', 'le', 'gt', 'ge', 'distance']))
        check("CREATE TABLE rings (id int, c circle)")
        check("INSERT INTO rings VALUES (1,'0,0,1'), (2,'3,4,2'), (3,'9,10,4'), (4,NULL)")
        check("SELECT circle_center(c), round(radius(c)) FROM rings ORDER BY c <-> '(1,0)'::point LIMIT 3")
        check("SELECT a.id,b.id,a.c <-> b.c AS gap FROM rings a,rings b "
              "WHERE a.c < b.c AND a.c <-> b.c > 0 ORDER BY gap,area(a.c),area(b.c)")
        for sql in ["SELECT radius($1), diameter($1)", "SELECT $1 <-> '1,2,3'::circle"]:
            for target in (0, 1):
                results.append(_conversation(client, sql, 0, b'<(2,3),0.5>', 0, target))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-circles-') as tmp:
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
        print(len(expected), 'circle observations matched PostgreSQL')
