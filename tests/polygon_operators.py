"""Compare polygon constructors, geometric predicates and region distances."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields if not code else [], rows(events), code))

        check('SELECT polygon(circle(point(41,71),3))')
        check('SELECT polygon(5,circle(point(4,9),12))')
        check('SELECT polygon(1,circle(point(4,9),12))','22023')
        check('SELECT polygon(circle(point(4,9),0))','0A000')
        check('SELECT box(point(3,8),point(7,1)), box(point(5,3))')
        check("SELECT polygon '((0,0),(0,5),(5,5),(5,0))' <-> point '(7,4)'")
        check("SELECT polygon '((0,0),(0,5),(5,5),(5,0))' <-> point '(1,4)'")
        check("SELECT polygon '((0,0),(0,5),(5,5),(5,0))' ~= polygon '((5,5),(0,5),(0,0),(5,0))'")
        check("SELECT polygon '((0,0),(0,5),(2,2),(5,5),(5,0))' @> polygon '((1,3),(4,3),(2,1))'")
        check("SELECT box '((0,0),(3,3))' <-> point '(6,7)'")
        check('CREATE TABLE shapes (p polygon, b box)')
        check('''INSERT INTO shapes
                 SELECT polygon(circle(point(10*x,10*y), 1+(x+y)%5)),
                        box(point(10*x,10*y), point(10*x+3,10*y+4))
                   FROM generate_series(1,8) x, generate_series(1,8) y''')
        check('INSERT INTO shapes VALUES (NULL,NULL)')
        check('CREATE INDEX shape_poly ON shapes USING spgist (p)')
        check('CREATE INDEX shape_box ON shapes USING spgist (b)')
        check("SELECT pg_get_indexdef('shape_poly'::regclass)")
        check("INSERT INTO shapes VALUES ('((1,2),(3,4),(1,3))','(1,2),(3,4)')")
        check('SET enable_seqscan=off')
        for mode in ('off', 'on'):
            check(f'SET enable_indexscan={mode}')
            check('SET enable_bitmapscan=' + ('on' if mode == 'off' else 'off'))
            for op in ('<<','>>','&<','&>','<<|','|>>','&<|','|&>','&&','~=','<@','@>'):
                check(f"SELECT count(*) FROM shapes WHERE p {op} polygon '((15,10),(37,50),(64,40),(70,25))'")
                check(f"SELECT count(*) FROM shapes WHERE b {op} box '((20,10),(60,50))'")
        check("UPDATE shapes SET p='((2,2),(3,4),(1,2))' WHERE b ~= '(1,2),(3,4)'")
        check("DELETE FROM shapes WHERE b << '(21,1),(21,3)'")
        check("SELECT count(*) FROM shapes WHERE p << polygon '((55,1),(56,2),(57,3))'")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-polygon-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            with closing(NamedClient(db.port)) as client:
                events = query(client, actual[-1][0])
                assert error_code(events) is None and rows(events) == expected[-1][2], events
        finally:
            db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'polygon observations matched PostgreSQL')


if __name__ == '__main__':
    main()
