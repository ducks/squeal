"""Compare integer and numeric disjunction filters."""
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
            check("CREATE TABLE wider (n bigint)")
            check("INSERT INTO wider SELECT i FROM generate_series(1,150) t(i)")
            check("CREATE TABLE probes (bucket int, n int, payload text)")
            check("INSERT INTO probes SELECT i%1000,i,repeat('a',64) FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX probe_idx ON probes(bucket,n)")
            check("VACUUM ANALYZE probes")
        check("SELECT count(*) FROM probes p JOIN wider w ON p.n=w.n AND p.n>42")
        for condition in ("bucket = 14 AND (n = 1 OR n = 14 OR n = 5 OR n IS NULL)",
                          "bucket = 14 AND (n = 3::int2 OR n = 14::int8 OR n = 2::int8)",
                          "bucket = 14 AND (n = 3::int2 OR n::int2 = 14::int8 OR n = 2::int8)",
                          "bucket = 14 AND (n = 14::numeric OR n = 2::int4 OR n = 3::numeric)",
                          "n = 14::numeric OR n = 2::int4 OR n = 3::numeric"):
            sql = "SELECT * FROM probes WHERE "+condition
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("SELECT 1234567890123::bigint > 1::smallint, 42::int = 42::bigint")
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
            print(layout, len(actual), 'numeric disjunction observations matched PostgreSQL')
