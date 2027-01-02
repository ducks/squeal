"""Compare routed record layouts with PostgreSQL."""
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

        if not restart:
            check("CREATE TABLE items(a int,b text,c int) PARTITION BY RANGE(a)")
            check("CREATE UNIQUE INDEX ON items(a,b)")
            check("CREATE TABLE leaf(x text,c int,a int,b text)")
            check("ALTER TABLE leaf DROP x")
            check("ALTER TABLE items ATTACH PARTITION leaf FOR VALUES FROM (0) TO (20)")
            check("INSERT INTO items VALUES(1,'one',3)")
            check("INSERT INTO items VALUES(1,'one',4) ON CONFLICT(a,b) DO UPDATE SET (a,b,c)=ROW(excluded.*) "
                  "WHERE items=(1,text 'one',3) AND excluded=(1,text 'one',4) RETURNING *")
            check("INSERT INTO items AS current_row VALUES(1,'one',5) ON CONFLICT(a,b) DO UPDATE SET (a,b,c)=ROW(excluded.*) "
                  "WHERE current_row.* = excluded.* RETURNING *")
            check("INSERT INTO items AS t VALUES(1,'one',6) ON CONFLICT(a,b) DO UPDATE SET (a,b,c)=ROW(excluded.*) "
                  "WHERE t.* <> excluded.* RETURNING c,b,a")
            check("INSERT INTO leaf VALUES(7,1,'one') ON CONFLICT(a,b) DO UPDATE SET (c,a,b)=ROW(excluded.*) RETURNING *")
        check("SELECT * FROM items")
        check("SELECT * FROM leaf")
        if restart:
            check("INSERT INTO items VALUES(1,'one',8) ON CONFLICT(a,b) DO UPDATE SET (a,b,c)=ROW(excluded.*) RETURNING *")
            check("DROP TABLE items")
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
            print(layout, len(actual), 'routed record observations matched PostgreSQL')
