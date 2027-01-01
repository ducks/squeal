"""Check filtered aggregate scans over heap tuple locations."""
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
            check("CREATE TABLE samples (a int, b text) WITH (fillfactor=10)")
            check("INSERT INTO samples SELECT x, 'same' FROM generate_series(1,85) t(x)")
            check("INSERT INTO samples VALUES(NULL,NULL),(NULL,'zz')")
            check("CREATE INDEX filter_idx ON samples USING brin(a int4_bloom_ops, b text_bloom_ops) "
                  "WITH (pages_per_range=1)")
        for condition in ["a = 50", "b = 'same'::text", "a IS NULL", "b IS NOT NULL"]:
            for bitmap in [False, True]:
                check(f"SET enable_seqscan = {int(not bitmap)}")
                check(f"SET enable_bitmapscan = {int(bitmap)}")
                select = f"SELECT count(ctid) FROM samples WHERE {condition}"
                check("EXPLAIN (COSTS OFF) " + select)
                check(select)
                plan = rows(query(client, "EXPLAIN " + select))
                expected = "Bitmap Heap Scan" if bitmap else "Seq Scan"
                assert expected in plan[1][0] and all("cost=" in row[0] for row in plan if "Cond:" not in row[0] and "Filter:" not in row[0]), plan
        if not restart:
            check("UPDATE samples SET a=200 WHERE a=50")
            check("INSERT INTO samples VALUES(50,NULL)")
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
            print(layout, len(actual), 'BRIN heap aggregate observations matched PostgreSQL')
