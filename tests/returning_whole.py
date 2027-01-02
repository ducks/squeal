"""Compare INSERT RETURNING target rows with PostgreSQL."""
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
            check("CREATE TABLE root(a int) PARTITION BY LIST(a)")
            check("CREATE TABLE branch PARTITION OF root FOR VALUES IN (1)")
            check("INSERT INTO root VALUES (1) RETURNING root")
            check("ALTER TABLE root ADD b text")
            check("CREATE TABLE other(b text, tmp int, a int)")
            check("ALTER TABLE other DROP tmp")
            check("ALTER TABLE root ATTACH PARTITION other FOR VALUES IN (2)")
            check("INSERT INTO root VALUES (1,NULL),(2,'a,b'),(1,''),(2,'x y') RETURNING root,tableoid::regclass,a")
            check("INSERT INTO root AS r VALUES(1,'hello') RETURNING r,r.a")
            check("INSERT INTO root AS r VALUES(1,'hidden') RETURNING root", "42703")
            check("INSERT INTO root VALUES(1,'bad') RETURNING root.root", "42703")
            check("CREATE TABLE collision(collision int, x text)")
            check("INSERT INTO collision VALUES (3,'three') RETURNING collision")
            check("BEGIN")
            check("INSERT INTO other VALUES ('value',2) RETURNING other")
            check("ROLLBACK")
        check("SELECT * FROM root ORDER BY a,b")
        if restart:
            check("INSERT INTO root VALUES(2,'after restart') RETURNING root")
            check("DROP TABLE root,collision")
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
            print(layout, len(actual), 'whole-row RETURNING observations matched PostgreSQL')
