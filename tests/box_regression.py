"""Compare box properties, area comparisons and temporary index-only access."""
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



        check('CREATE TABLE parcels (b box)')
        check('CREATE INDEX parcel_tree ON parcels USING spgist (b)')
        check('CREATE TEMP TABLE lots (b box)')
        check('INSERT INTO lots SELECT box(point(i,i),point(i*2,i*2)) FROM generate_series(1,50) i')
        check('CREATE INDEX parcel_tree ON lots USING spgist (b)')
        check("INSERT INTO lots VALUES (NULL), ('(0,0),(0,100)'), ('(0,0),(0,Infinity)')")
        check("SELECT width(b), height(b), area(b), center(b), @@(b) AS mid FROM lots WHERE b << '(5,4),(6,4)'")
        for op in ('=','<=','>=','<','>'):
            check(f"SELECT count(*) FROM lots WHERE b {op} box '(1,3),(3,5)'")
        check("SELECT box '(1,1),(3,3)' = box '(0,0),(4,1)', box '(1,1),(3,3)' ~= box '(0,0),(4,1)'")
        check('SET enable_seqscan=off')
        sql = "SELECT * FROM lots WHERE b << '(5,4),(6,4)'"
        check('EXPLAIN (COSTS OFF) ' + sql)
        check(sql)
        check('BEGIN')
        check('DROP INDEX parcel_tree')
        check('ROLLBACK')
        check('EXPLAIN (COSTS OFF) ' + sql)
        check('DROP INDEX pg_temp.parcel_tree')
        check("SELECT pg_get_indexdef('public.parcel_tree'::regclass)")
        check('DROP INDEX public.parcel_tree')
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-box-') as tmp:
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
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'box observations matched PostgreSQL')


if __name__ == '__main__':
    main()
