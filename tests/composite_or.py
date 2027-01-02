"""Compare scalar-array scans on composite integer indexes."""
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
            check("CREATE TABLE keys_table (bucket int, n int, payload int)")
            check("INSERT INTO keys_table SELECT i%1000,i,i+5 FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX pair_idx ON keys_table(bucket,n)")
            check("INSERT INTO keys_table VALUES (7,1007,2),(7,NULL,1),(NULL,7,8)")
            check("VACUUM ANALYZE keys_table")
        for condition in ["bucket = 7 AND (n = 1 OR n = 7 OR n = 707)",
                          "bucket = 7 AND (n = 1007 OR n = 7 OR n = 1007)"]:
            sql = "SELECT * FROM keys_table WHERE "+condition
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        for expr in ("(SELECT 4 + 3)", "(SELECT NULL::int)"):
            sql=f"SELECT * FROM keys_table WHERE bucket = 7 AND (n = 1 OR n = {expr} OR n = 1007)"
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("SELECT * FROM keys_table WHERE (7 = n OR n = 8) AND bucket = 7")
        check("SELECT * FROM keys_table WHERE bucket = 7 AND (n = 3 OR n = 2)")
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
            print(layout, len(actual), 'integer composite OR observations matched PostgreSQL')
