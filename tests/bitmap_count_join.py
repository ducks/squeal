"""Compare indexed count joins with mixed disjunctions."""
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
            for table in ("letters","digits"):
                check(f"CREATE TABLE {table} (k int,n int,flag int,payload text)")
                check(f"INSERT INTO {table} SELECT i%100,i%1000,i,repeat('x',64) FROM generate_series(1,10000) t(i)")
                check(f"CREATE INDEX {table}_key ON {table}(k)")
                check(f"VACUUM ANALYZE {table}")
        for source in ["letters, digits WHERE", "letters JOIN digits ON"]:
            for qualifier in ["letters","digits"]:
                sql=(f"SELECT count(*) FROM {source} letters.k=14 AND "
                     f"(digits.n=14 OR {qualifier}.n=114 OR digits.flag=9) AND digits.k=letters.k")
                check("EXPLAIN (COSTS OFF) "+sql)
                check(sql)
        check("SET enable_seqscan = off")
        check("SET enable_hashjoin = off")
        sql=("SELECT count(*) FROM letters LEFT JOIN digits ON letters.k=14 AND "
             "(digits.n=14 OR digits.n=114 OR digits.flag=9) AND digits.k=letters.k")
        check("EXPLAIN (COSTS OFF) "+sql)
        check(sql)
        check(sql.replace("letters.k=14","letters.k=10"))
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
            print(layout, len(actual), 'bitmap count join observations matched PostgreSQL')
