"""Compare INSERT RETURNING tableoid with PostgreSQL."""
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

        def raw(sql, expected):
            events=query(client,sql)
            assert error_code(events) is None, (sql,events)
            actual=rows(events)
            for row,name in zip(actual,expected,strict=True):
                oid=rows(query(client,f"SELECT oid FROM pg_class WHERE relname='{name}'"))
                assert [row]==oid, (sql,row,oid)
            results.append((sql,expected))

        scan = "SELECT tableoid::regclass,* FROM root ORDER BY a,b"
        if not restart:
            check("CREATE TABLE plain (a int)")
            check("INSERT INTO plain VALUES (1),(2) RETURNING tableoid::regclass,*")
            check("CREATE TABLE root (a int,b int) PARTITION BY RANGE(a,b)")
            check("CREATE TABLE branch (b int,a int) PARTITION BY RANGE ((b+0))")
            check("CREATE TABLE tip PARTITION OF branch FOR VALUES FROM (1) TO (5)")
            check("CREATE TABLE edge PARTITION OF branch DEFAULT")
            check("ALTER TABLE root ATTACH PARTITION branch FOR VALUES FROM (1,1) TO (1,10)")
            check("CREATE TABLE rest PARTITION OF root DEFAULT")
            check("INSERT INTO root VALUES (1,7),(2,2),(1,4),(1,6),(2,4) RETURNING tableoid::regclass,*")
            check("INSERT INTO branch VALUES (1,1),(8,1) RETURNING branch.tableoid::regclass,branch.*")
            check("INSERT INTO root (b,a) SELECT s.a,1 FROM generate_series(2,12) s(a) RETURNING tableoid::regclass,*")
            raw("INSERT INTO root VALUES (1,2),(1,7),(5,5) RETURNING tableoid", ["tip","edge","rest"])
            check("BEGIN")
            check("INSERT INTO root VALUES (1,1) RETURNING a,tableoid::regclass,b")
            check("ROLLBACK")
        check(scan)
        if restart:
            check("INSERT INTO root VALUES (1,2),(1,8) RETURNING tableoid::regclass,*,tableoid::regclass")
            check("INSERT INTO tip VALUES (3,1) RETURNING tableoid::regclass,*")
            check(scan)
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
            print(layout, len(actual), 'tableoid RETURNING observations matched PostgreSQL')
