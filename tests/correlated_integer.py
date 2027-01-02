"""Compare dependent index-only scalar lookups."""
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
            check("CREATE TABLE buckets (key int,n int,payload text)")
            check("INSERT INTO buckets SELECT i%1000,i,'value' FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX bucket_idx ON buckets(key,n)")
            check("VACUUM ANALYZE buckets")
        check("SET enable_seqscan = off")
        for op in ["+ 1","- 1"]:
            sql = ("SELECT count(*) FROM buckets x WHERE x.key = 7 OR x.key = "
                   f"(SELECT y.n FROM buckets y WHERE y.key = x.n {op} LIMIT 1)")
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("SELECT count(*) FROM buckets x WHERE x.key = "
              "(SELECT y.n FROM buckets y WHERE y.key = x.n + 1)", "21000")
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
            print(layout, len(actual), 'integer dependent integer observations matched PostgreSQL')
