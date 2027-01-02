"""Compare partition leaf scans with PostgreSQL."""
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

        plan = "EXPLAIN (COSTS OFF) SELECT * FROM "
        if not restart:
            check("CREATE TABLE items(a int,b int) PARTITION BY LIST(a)")
            check(plan + "items")
            check("CREATE TABLE branch PARTITION OF items FOR VALUES IN (1) PARTITION BY LIST(b)")
            check(plan + "items")
            check(plan + "branch")
            check(plan + "ONLY items")
            check("CREATE TABLE first_leaf PARTITION OF branch FOR VALUES IN (1)")
            check(plan + "items")
            check("CREATE TABLE second_leaf PARTITION OF items FOR VALUES IN (2)")
            check("INSERT INTO items VALUES(1,1),(2,2)")
        check(plan + "items")
        check(plan + "items TABLESAMPLE bernoulli(100)")
        check("SELECT * FROM items TABLESAMPLE bernoulli(100)")
        check("SELECT tableoid::regclass,* FROM items")
        check("SELECT * FROM ONLY items")
        if restart:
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
            print(layout, len(actual), 'partition leaf scan observations matched PostgreSQL')
