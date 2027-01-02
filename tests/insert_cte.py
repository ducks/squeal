"""Compare single writable WITH queries with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        scan = "SELECT tableoid::regclass,* FROM root ORDER BY a,b"
        grouped = ("WITH ins(a,b,c) AS (INSERT INTO root(b,a) "
                   "SELECT s.a,1 FROM generate_series(2,12) s(a) RETURNING tableoid::regclass,*) "
                   "SELECT a,b,min(c),max(c) FROM ins GROUP BY a,b ORDER BY 1")
        if not restart:
            check("CREATE TABLE root(a int,b int) PARTITION BY RANGE(a,b)")
            check("CREATE TABLE branch(b int,a int) PARTITION BY RANGE((b+0))")
            check("CREATE TABLE tip PARTITION OF branch FOR VALUES FROM (2) TO (5)")
            check("CREATE TABLE edge PARTITION OF branch DEFAULT")
            check("ALTER TABLE root ATTACH PARTITION branch FOR VALUES FROM (1,2) TO (1,10)")
            check("CREATE TABLE tail PARTITION OF root DEFAULT")
            check(grouped)
            check("CREATE TABLE plain(a int NOT NULL,b text)")
            check("WITH ins AS (INSERT INTO plain VALUES(1,'one'),(2,'two') RETURNING *) "
                  "SELECT p.a,p.b FROM ins p WHERE p.a=2")
            check("WITH ins(k) AS (INSERT INTO plain VALUES(3,'three') RETURNING *) "
                  "SELECT k,b FROM ins")
            check("WITH ins AS (INSERT INTO plain VALUES(4,'four') RETURNING a) SELECT bad FROM ins", "42703")
            check("WITH ins AS (INSERT INTO plain VALUES(5,'five') RETURNING a) SELECT 1/(a-5) FROM ins", "22012")
            check("WITH ins AS (INSERT INTO plain VALUES(6,'six'),(NULL,'bad') RETURNING a) SELECT a FROM ins", "23502")
            check("BEGIN")
            check("WITH ins AS (INSERT INTO plain VALUES(7,'seven') RETURNING a) SELECT count(*) FROM ins")
            check("ROLLBACK")
        check(scan)
        check("SELECT * FROM plain ORDER BY a")
        if restart:
            check(grouped)
            check("SELECT count(*) FROM root")
            check("DROP TABLE root,plain")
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
            print(layout, len(actual), 'writable WITH observations matched PostgreSQL')
