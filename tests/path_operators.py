"""Compare path operators, result metadata and conversions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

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

        check("CREATE TABLE trails(id int, p path)")
        check("INSERT INTO trails VALUES (1,'[(0,0),(3,4)]'), (2,'((0,0),(3,0),(3,4))'),"
              "(3,'[(0,1)]'),(4,'((1,2))'),(5,NULL),(6,'[(1,2),(4,3),(7,8)]')")
        check("SELECT id, area(p), length(p), @-@ p, npoints(p) FROM trails ORDER BY id")
        check("SELECT id, p::polygon, polygon(p) FROM trails WHERE isclosed(p) ORDER BY id")
        check("SELECT p::polygon FROM trails WHERE isopen(p)", '22023')
        check("SELECT id, pclose(p)::polygon::path, box(pclose(p)::polygon) FROM trails ORDER BY id")
        check("SELECT polygon(box '(8,1),(2,3)'), box '(2,2),(3,3)'::polygon::box")
        for op in ['=', '<', '>', '<=', '>=', '+']:
            check(f"SELECT a.id,b.id,a.p {op} b.p FROM trails a,trails b ORDER BY a.id,b.id")
        for op in ['+', '-', '*', '/', '@>']:
            for pt in ["point '(-3,4)'", "point '(0,1)'", "NULL::point"]:
                check(f"SELECT p {op} {pt} FROM trails ORDER BY id")
        check("SELECT path '[(1,2)]' / point '(0,0)'", '22012')
        check("SELECT area(path '((1e300,1),(1,1e300))')", '22003')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-paths-') as tmp:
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
        print(len(expected), 'path observations matched PostgreSQL')
