"""Compare region GiST probes and rechecks through restart on both layouts."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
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

        if not restart:
            check("CREATE TABLE regions(id int, c circle, p polygon)")
            check("INSERT INTO regions VALUES (1,'0,0,1','((0,0),(0,3),(3,0))'),"
                  "(2,'1.9,1.9,1','((3,3),(3,2),(2,3))'), (3,NULL,NULL),"
                  "(4,'0,0,NaN',NULL),(5,'2.0000001,0,1',NULL)")
            check("CREATE INDEX rings_idx ON regions USING gist (c)")
            check("CREATE INDEX triangles_idx ON regions USING gist (p)")
            for sql in ["SELECT c FROM regions WHERE c && circle(point(1,-2),1) ORDER BY area(c)",
                        "SELECT p FROM regions WHERE p @> polygon '((1,1),(1,2),(2,1))' "
                        "ORDER BY (poly_center(p))[0]"]:
                check("EXPLAIN (COSTS OFF) " + sql)
                check(sql)
            values = [f"({i},'{i},0,1','(({i},0),({i},3),({i+3},0))')" for i in range(10,110)]
            check("INSERT INTO regions VALUES " + ','.join(values))
        for seq in ['on', 'off']:
            check(f"SET enable_seqscan={seq}")
            check("SET enable_bitmapscan=off")
            if seq == "off":
                check("EXPLAIN (COSTS OFF) SELECT id FROM regions WHERE c && circle '0,0,1'")
                check("EXPLAIN (COSTS OFF) SELECT id FROM regions WHERE p @> polygon '((0,0),(1,2),(2,0))'")
            for op in ['&&', '@>', '<@']:
                for shape in ['0,0,1', '45,0,2', '85,0,0', '15,0,NaN']:
                    check(f"SELECT id FROM regions WHERE c {op} circle '{shape}' ORDER BY id")
                for x in [0, 22, 70]:
                    poly = f"(({x},0),({x+1},2),({x+2},0))"
                    check(f"SELECT id FROM regions WHERE p {op} polygon '{poly}' ORDER BY id")
        if not restart:
            check("DELETE FROM regions WHERE id=45")
            check("UPDATE regions SET c='1,1,1' WHERE id=90")
            check("SELECT id FROM regions WHERE c && circle '0,0,1' ORDER BY id")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'region index observations matched PostgreSQL')
