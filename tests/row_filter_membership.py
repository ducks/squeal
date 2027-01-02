"""Compare membership of row constructors."""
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
            check("CREATE TABLE pairs(k int,n int,label text)")
            check("INSERT INTO pairs SELECT i%1000,i,'example' FROM generate_series(1,10000) t(i)")
            check("CREATE INDEX pair_key ON pairs(k,n)")
            check("VACUUM ANALYZE pairs")
        sql="SELECT * FROM pairs WHERE (k,n) IN ((2,1002),(NULL,NULL))"
        check("EXPLAIN (COSTS OFF) "+sql)
        check(sql)
        check("SELECT k,n,(k,n) IN ((2,1002),(NULL,NULL)) FROM pairs WHERE k = 2 ORDER BY n")
        check("SELECT k,n,(k,n) NOT IN ((2,1002),(3,NULL)) FROM pairs WHERE k = 2 ORDER BY n")
        check("SELECT count(*) FROM pairs WHERE (k,n) IN ((1,NULL),(3,3),(8,8))")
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
            print(layout, len(actual), 'row membership observations matched PostgreSQL')
