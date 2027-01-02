"""Compare ONLY unique indexes with PostgreSQL."""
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

        scan = "SELECT indexrelid::regclass,indisvalid FROM pg_index WHERE indrelid='items'::regclass"
        update = " ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *"
        if not restart:
            check("CREATE TABLE items(a int,b text) PARTITION BY RANGE(a)")
            check("CREATE TABLE branch PARTITION OF items FOR VALUES FROM (0) TO (10) PARTITION BY RANGE(a)")
            check("CREATE TABLE leaf PARTITION OF branch FOR VALUES FROM (0) TO (5)")
            check("CREATE UNIQUE INDEX ON ONLY branch(a)")
            check("CREATE UNIQUE INDEX ON ONLY items(a)")
            check("ALTER INDEX items_a_idx ATTACH PARTITION branch_a_idx")
            check("INSERT INTO items VALUES(2,'two')")
            check("INSERT INTO branch VALUES(2,'bad')" + update, "42P10")
            check(scan)
            check("CREATE UNIQUE INDEX ON leaf(a)")
            check("INSERT INTO items VALUES(2,'bad')" + update, "42P10")
            check("ALTER INDEX branch_a_idx ATTACH PARTITION leaf_a_idx")
            check("INSERT INTO branch VALUES(2,'dos')" + update)
        check(scan)
        check("SELECT * FROM items")
        if restart:
            check("INSERT INTO items VALUES(2,'zwei')" + update)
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
            print(layout, len(actual), 'ONLY unique indexes observations matched PostgreSQL')
