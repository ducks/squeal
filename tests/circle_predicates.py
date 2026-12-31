"""Compare spatial circle joins, bounds and distances with PostgreSQL."""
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

        check("CREATE TABLE rings (id int, c circle)")
        check("INSERT INTO rings VALUES (1,'0,0,1'), (2,'3,4,4'), (3,'3,4,0'), "
              "(4,NULL), (5,'3,4,NaN'), (6,'0,0,1.00000001'), (7,'-2,0,1')")
        for op in ['~=', '&&', '<<', '>>', '&<', '&>', '<<|', '|>>', '&<|', '|&>', '@>', '<@']:
            check(f"SELECT a.id,b.id,a.c {op} b.c FROM rings a,rings b ORDER BY a.id,b.id")
            check(f"SELECT id FROM rings WHERE c {op} '(1,0),1' ORDER BY id")
        for p in ["point '(0,0)'", "point '(0,1)'", "point '(12,2)'", 'NULL::point']:
            check(f"SELECT id,c @> {p},{p} <@ c,c <-> {p},{p} <-> c FROM rings ORDER BY id")
        for poly in ["polygon '((3,1),(3,3),(1,0))'", "polygon '((4,4))'", 'NULL::polygon']:
            check(f"SELECT id,c <-> {poly},{poly} <-> c FROM rings ORDER BY id")
        check("SELECT circle '1e308,0,1e308' << circle '0,0,1'", "22003")
        check("SELECT circle '1,2,3' && point '(1,1)'", "42883")
        check("SELECT box(c), c::box FROM rings ORDER BY id")
        check("SELECT c::polygon, polygon(c) FROM rings WHERE id IN (1,2,4) ORDER BY id")
        check("SELECT circle(box '((1,2),(3,5))'), box '((3,5),(1,2))'::circle")
        check("SELECT polygon '((1,1),(1,3),(2,1))'::circle, circle(NULL::polygon)")
        for op in ["+", "-", "*", "/"]:
            check(f"SELECT id, c {op} point '(3,-4)' FROM rings ORDER BY id")
            check(f"SELECT NULL::circle {op} point '(2,3)', circle '1,1,4' {op} NULL::point")
        check("SELECT circle '1,2,3' / point '(0,0)'", "22012")
        check("SELECT circle '0,0,1e308' * point '(2,0)'", "22003")
        check("SELECT circle '1,2,0'::polygon", "0A000")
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
