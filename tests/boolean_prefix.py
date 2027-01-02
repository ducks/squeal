"""Compare Boolean prefix ordering across write and restart."""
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
            check("CREATE TABLE counts (active bool, n int, label text, UNIQUE(active,n))")
            check("INSERT INTO counts VALUES (true,NULL,'x'),(false,2,'b'),(NULL,4,'z'),"
                  "(false,5,'c'),(true,1,'d'),(true,2,'e')")
        check("SET enable_seqscan = off")
        for condition in ("ORDER BY active,n","WHERE active ORDER BY n","WHERE active = true ORDER BY n DESC",
                          "WHERE NOT active ORDER BY n","WHERE active IS TRUE ORDER BY n DESC",
                          "WHERE active IS FALSE ORDER BY n DESC"):
            sql = "SELECT * FROM counts "+condition+" LIMIT 4"
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("INSERT INTO counts VALUES (true,8,'n')" if not restart else "SELECT count(*) FROM counts")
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
            print(layout, len(actual), 'Boolean prefix observations matched PostgreSQL')
