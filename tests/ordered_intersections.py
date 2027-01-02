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
        for condition in ("k IN (5,7,11) AND k = ANY('{4,5,6}')",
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
