"""Compare bitmap intersections with disjunctive index quals."""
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
            results.append((sql, rows(events)))

        if not restart:
            check("CREATE TABLE events (category int, bucket int, n int, payload text)")
            check("INSERT INTO events SELECT i%100,i%1000,i,repeat('x',64) FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX event_category ON events(category)")
            check("CREATE INDEX event_bucket ON events(bucket,n)")
            check("VACUUM ANALYZE events")
        for i,condition in enumerate(("bucket = 14 AND (n = 14 OR n = 3) OR bucket = 20",
                                        "category = 14 AND (bucket = 14 OR bucket = 22 OR n < 3) OR bucket = 20",
                                        "category = 14 AND (bucket = 14 OR bucket = 22 OR bucket = 99 AND n = 2)")):
            sql = f"SELECT count(*) FROM events WHERE {condition}"
            if i==0:
                check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        for condition in ("bucket = 32 OR bucket = 65", "bucket < 5 OR bucket < 9 OR 3 > bucket", "bucket > 981 OR 997 <= bucket", "bucket = 32 OR 32 = bucket"):
            sql = f"SELECT count(*) FROM events WHERE category = 32 AND ({condition})"
            if condition.startswith("bucket = 32 OR bucket"):
                check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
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
            print(layout, len(actual), 'bitmap array observations matched PostgreSQL')
