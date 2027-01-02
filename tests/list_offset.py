"""Compare integer expression LIST keys with PostgreSQL."""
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

        scan = "SELECT tableoid::regclass,* FROM items ORDER BY a,b"
        if not restart:
            check("CREATE TABLE items(a int,b int) PARTITION BY LIST ((a+2))")
            check("CREATE TABLE branch PARTITION OF items FOR VALUES IN (3) PARTITION BY RANGE(b)")
            check("INSERT INTO items VALUES (1,8)", "23514")
            check("CREATE TABLE low PARTITION OF branch FOR VALUES FROM (0) TO (5)")
            check("CREATE TABLE high (b int,a int)")
            check("ALTER TABLE branch ATTACH PARTITION high FOR VALUES FROM (5) TO (10)")
            check("INSERT INTO items VALUES (1,1),(1,6)")
            check("INSERT INTO items VALUES (2,1)","23514")
            check("INSERT INTO low VALUES (2,1)","23514")
            check("INSERT INTO high VALUES (9,2)","23514")
            check("INSERT INTO items VALUES (2147483647,1)", "22003")
            check("CREATE TABLE rest PARTITION OF items DEFAULT")
            check("INSERT INTO items VALUES (NULL,5),(2,7)")
            check("CREATE TABLE occupied PARTITION OF items FOR VALUES IN (4)", "23514")
            check("CREATE TABLE sizes(n int) PARTITION BY LIST(abs(n))")
            check("CREATE TABLE small PARTITION OF sizes FOR VALUES IN (2)")
            check("INSERT INTO sizes VALUES (-2),(2)")
            check("INSERT INTO sizes VALUES (-3)", "23514")
        check(scan)
        check("SELECT pg_get_partkeydef('items'::regclass)")
        check("SELECT pg_get_partition_constraintdef('low'::regclass)")
        check("SELECT pg_get_partition_constraintdef('small'::regclass)")
        if restart:
            check("INSERT INTO high VALUES (7,1)")
            check("INSERT INTO rest VALUES (1,4)", "23514")
            check(scan)
            check("DROP TABLE sizes,items")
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
            print(layout, len(actual), 'LIST expression observations matched PostgreSQL')
