"""Compare point operations, heap and GiST results and crash restoration."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events[:3])
            meta = [(c['name'], c['oid']) for e in events if e['tag']=='T'
                    for c in e['columns']]
            tags = [e['command'] for e in events if e['tag']=='C']
            records.append((sql, meta, tags, rows(events)))

        def probe():
            for clause in ["p ~= '(3,3)'::point", "p ~= '(0,0)'::point",
                           "p <@ box '(2,2),(4,4)'", "p <@ box '(0,0),(0,0)'"]:
                check("SELECT count(*) FROM places WHERE " + clause)
                check("SELECT id FROM places WHERE " + clause + " ORDER BY id")

        if not restart:
            check("CREATE TABLE places (id int, p point)")
            check("INSERT INTO places SELECT i,point(i,i) FROM generate_series(1,600) s(i)")
            check("""INSERT INTO places VALUES (0,'(0,0)'),(-1,'(0.0000009,0)'),
                  (-2,'(-0.0000011,0)'),(-3,NULL)""")
            check("SELECT p[0], p[1], p[3] FROM places WHERE id = 3")
            check("""SELECT p << '(1,2)', p >> '(1,2)', p <<| '(1,2)', p |>> '(1,2)',
                     p ~= '(1,2)', p <-> '(0,0)' FROM places WHERE id < 4 ORDER BY id""")
            check("""SELECT p <@ path '[(0,0),(2,2),(4,0)]',
                     box '(1,1),(3,3)' @> p FROM places WHERE id < 6 ORDER BY id""")
            check("CREATE INDEX places_gist ON places USING gist(p)")
            check("SET enable_indexscan=off")
            check("SET enable_bitmapscan=off")
            probe()
            check("RESET enable_indexscan")
            check("INSERT INTO places VALUES (999,'(3,3)')")
            check("UPDATE places SET p='(1,1)' WHERE id=4")
            check("DELETE FROM places WHERE id=2")
            check("BEGIN")
            check("TRUNCATE places")
            check("SELECT count(*) FROM places WHERE p ~= '(0,0)'::point")
            check("ROLLBACK")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SELECT relam FROM pg_class WHERE relname = 'places_gist'")
        if native:
            for clause in ["p ~= '(3,3)'::point", "p <@ box '(1,1),(5,5)'"]:
                events = query(client, 'EXPLAIN (COSTS OFF) SELECT count(*) FROM places WHERE ' + clause)
                assert error_code(events) is None, events
                assert 'Index Scan using places_gist' in str(rows(events)), rows(events)
        probe()
        # PostgreSQL GiST can miss nonfinite coordinates depending on page
        # splits. Compare this edge against its sequential point semantics.
        if not native:
            assert error_code(query(client,"SET enable_seqscan=on")) is None
            assert error_code(query(client,"SET enable_indexscan=off")) is None
        if not restart:
            assert error_code(query(client,"INSERT INTO places VALUES (-4,'(NaN,NaN)'),(-5,'(Infinity,0)')")) is None
        for point in ('(NaN,NaN)', '(Infinity,0)', '(3,3)'):
            check(f"SELECT id FROM places WHERE p ~= '{point}'::point ORDER BY id")
    return records


def main():
    with tempfile.TemporaryDirectory() as root:
        base = Path(root)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, native=True)
            for a, b in zip(actual, expected, strict=True):
                assert a == b, (a,b)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            restored = observe(db.port, restart=True, native=True)
            assert restored == expected[-len(restored):], restored
        finally:
            db.kill()
        print(len(actual), 'point and GiST observations plus restart passed')


if __name__ == '__main__':
    main()
