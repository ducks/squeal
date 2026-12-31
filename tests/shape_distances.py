"""Compare path and polygon distances with PostgreSQL."""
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

        check("CREATE TABLE shapes (id int, p path, g polygon)")
        shapes = ["(0,0)", "(0,0),(8,0),(8,8),(0,8)", "(0,4),(9,4)",
                  "(1,1),(1,2),(2,1)", "(11,13),(15,10),(8,14)",
                  "(1,10),(2,12),(3,10)", "(4,4),(4,4)", "(-3,-4),(-3,4)"]
        for i, coords in enumerate(shapes):
            check(f"INSERT INTO shapes VALUES ({i},'({coords})','({coords})')")
        check("INSERT INTO shapes VALUES (8,NULL,NULL)")
        for digits in [-3, 1]:
            check(f"SET extra_float_digits TO {digits}")
            for expr in ["a.p <-> b.p", "a.g <-> b.g", "popen(a.p) <-> b.p",
                         "popen(a.p) <-> popen(b.p)", "a.p <-> popen(b.p)"]:
                check(f"SELECT a.id,b.id,{expr} FROM shapes a,shapes b ORDER BY 1,2")
            for pt in ["point '(1,1)'", "point '(23,11)'", "NULL::point"]:
                check(f"SELECT p <-> {pt}, g <-> {pt} FROM shapes ORDER BY id")
            check("SELECT p <-> '[(7,5),(5,2)]', g <-> '((0,0))' FROM shapes ORDER BY id")
            check("SELECT path '[(NaN,0),(1,1)]' <-> path '[(1,1),(2,3)]'")
        check("SELECT path '[(1e308,0),(-1e308,0)]' <-> path '[(0,1),(2,5)]'", "22003")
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
            with closing(Client(sq.port)) as client:
                large = ','.join(['(1,1)'] * 1001)
                events = query(client, f"SELECT path '[{large}]' <-> path '({large})'")
                assert error_code(events) == "54000", events
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'shape distance observations matched PostgreSQL')
