"""Compare partitioned CHECK constraints with PostgreSQL."""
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
        constraints = ("SELECT conrelid::regclass,conkey,conislocal,coninhcount,connoinherit "
                       "FROM pg_constraint WHERE conname='valid_b' ORDER BY 1")
        add = "ALTER TABLE root ADD CONSTRAINT valid_b CHECK (a=1 AND b < 5)"
        drop = "ALTER TABLE root DROP CONSTRAINT valid_b"
        if not restart:
            check("CREATE TABLE root (a int,b int) PARTITION BY RANGE(a,b)")
            check("CREATE TABLE branch (b int,a int) PARTITION BY RANGE ((b+0))")
            check("CREATE TABLE tip (LIKE branch)")
            check("ALTER TABLE tip DROP a")
            check("ALTER TABLE tip ADD a int")
            check("ALTER TABLE branch ATTACH PARTITION tip FOR VALUES FROM (1) TO (7)")
            check("ALTER TABLE root ATTACH PARTITION branch FOR VALUES FROM (1,1) TO (1,10)")
            check("CREATE TABLE other PARTITION OF root FOR VALUES FROM (2,0) TO (3,0)")
            check("INSERT INTO root VALUES (1,5)")
            check(add,"23514")
            check(constraints)
            check("TRUNCATE root")
            check("INSERT INTO root VALUES (1,2)")
            check("BEGIN")
            check(add)
            check(constraints)
            check("ROLLBACK")
            check(constraints)
            check(add)
            check(add,"42710")
            check("ALTER TABLE tip DROP CONSTRAINT valid_b","42P16")
            check("INSERT INTO root VALUES (1,3),(1,6)", "23514")
            check("INSERT INTO root VALUES (2,3)", "23514")
            check("INSERT INTO root VALUES (3,3)", "23514")
            check("INSERT INTO root VALUES (1,9)", "23514")
            check("INSERT INTO branch VALUES (6,1)", "23514")
            check("INSERT INTO tip VALUES (6,1)", "23514")
            check("INSERT INTO root VALUES (1,4)")
        check(constraints)
        check(scan)
        if restart:
            check("INSERT INTO root VALUES (1,5)", "23514")
            check("BEGIN")
            check(drop)
            check(constraints)
            check("ROLLBACK")
            check(constraints)
            check(drop)
            check(constraints)
            check("INSERT INTO root VALUES (1,5),(2,2)")
            check(scan)
            check("DROP TABLE root")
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
            print(layout, len(actual), 'partition CHECK observations matched PostgreSQL')
