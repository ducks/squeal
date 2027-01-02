"""Compare forced mixed-type BRIN scans and heap rechecks."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE samples (a int2,b int8,c real,d float8,e bit(3),f timestamp)")
            check("INSERT INTO samples VALUES (5,15,0.1,0.1,'001','2022-01-01'),"
                  "(10,20,1.3,1.3,'111','2022-01-02'),(NULL,NULL,NULL,NULL,NULL,NULL)")
            check("CREATE INDEX filter_idx ON samples USING brin(a,b,c,d,e,f)")
        check("SET timezone='UTC'")
        for condition in ["a = 5::integer", "a < 80000::bigint", "b >= 16::smallint",
                          "a >= 6::bigint", "b > 10::integer", "a > 40000::integer",
                          "c > 0.1::float8", "c = 0.1::float8", "d <= 0.1::real",
                          "e < '111'::bit(3)", "f > '2022-01-01'::timestamptz"]:
            for bitmap in [False, True]:
                check(f"SET enable_seqscan = {int(not bitmap)}")
                check(f"SET enable_bitmapscan = {int(bitmap)}")
                select = f"SELECT array_agg(ctid) FROM samples WHERE {condition}"
                plan = rows(query(client, "EXPLAIN " + select))
                expected = "Bitmap Heap Scan" if bitmap else "Seq Scan"
                assert len(plan)>1 and expected in plan[1][0], (select, plan)
                check(select)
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
            print(layout, len(actual), 'BRIN widening observations matched PostgreSQL')
