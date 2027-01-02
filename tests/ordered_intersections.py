"""Compare integer index key intersections."""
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
            check("CREATE TABLE probes (k int)")
            check("INSERT INTO probes SELECT i FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX probes_k ON probes(k)")
            check("VACUUM ANALYZE probes")
            check("CREATE TABLE groups_idx (bucket int,n int,payload int)")
            check("INSERT INTO groups_idx SELECT i%1000,i,i+1 FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX grouped ON groups_idx(bucket,n)")
            check("VACUUM ANALYZE groups_idx")
        check("SET enable_seqscan = off")
        for sql in ["SELECT bucket,n FROM groups_idx WHERE bucket > -1 AND bucket >= 0 AND n = 3000 ORDER BY bucket",
                    "SELECT bucket,n FROM groups_idx WHERE bucket < 3 AND bucket <= 2 AND n = 1001 ORDER BY bucket",
                    "SELECT payload FROM groups_idx WHERE (bucket,n) > (NULL,5)"]:
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("SELECT k FROM probes WHERE k>200 AND k<800 ORDER BY k DESC LIMIT 1")
        check("SELECT k FROM probes WHERE k>=800 AND k<=200 ORDER BY k LIMIT 3")
        for condition in ("k > 9996 AND k >= 9999", "k < 4 AND k < (-1)::bigint",
                          "k IN (1,4,7) AND k < (-1)::bigint","k IN (5,7,11) AND k = ANY('{4,5,6}')",
                          "k = ANY('{5,7,11}') AND k = ANY('{9,10}'::bigint[])",
                          "k = ANY(NULL)", "k = ANY('{NULL,NULL,NULL}')",
                          "k IS NULL AND k IS NULL"):
            sql = "SELECT k FROM probes WHERE "+condition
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
            print(layout, len(actual), 'ordered intersections observations matched PostgreSQL')
