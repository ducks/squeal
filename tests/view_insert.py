"""Compare inserts through views with PostgreSQL."""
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
            check("CREATE TABLE base(a int PRIMARY KEY,b int DEFAULT 8)")
            check("CREATE VIEW items AS SELECT * FROM base")
            check("INSERT INTO items(a) VALUES(1) RETURNING *")
            check("INSERT INTO items VALUES(1,3) ON CONFLICT(a) DO UPDATE SET b=items.b+excluded.b RETURNING *")
            check("INSERT INTO items AS v VALUES(1,4) ON CONFLICT(a) DO UPDATE SET b=v.b+excluded.b RETURNING v.*")
            check("EXPLAIN (COSTS OFF) INSERT INTO items VALUES(1,1) ON CONFLICT(a) DO NOTHING")
            check("EXPLAIN (COSTS OFF, FORMAT JSON) INSERT INTO items VALUES(1,1) ON CONFLICT(a) DO NOTHING")
            check("EXPLAIN (COSTS OFF) INSERT INTO items AS v VALUES(1,1) ON CONFLICT(a) DO NOTHING")
            check("INSERT INTO items VALUES(1,7) ON CONFLICT(a) WHERE items.b=7 DO NOTHING")
            check("INSERT INTO items VALUES(1,2)", "23505")
            check("INSERT INTO items VALUES(2,2),(1,1)", "23505")
        check("SELECT * FROM base ORDER BY a")
        check("SELECT * FROM items ORDER BY a")
        if restart:
            check("INSERT INTO items VALUES(1,6) ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("INSERT INTO items VALUES(2,4) ON CONFLICT(a) DO NOTHING RETURNING *")
            check("DROP VIEW items")
            check("DROP TABLE base")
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
            print(layout, len(actual), 'view insert observations matched PostgreSQL')
