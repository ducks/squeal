"""Check LIKE descriptors."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE original(a int PRIMARY KEY,b text)")
            check("CREATE VIEW displayed AS SELECT * FROM original")
            check("CREATE TABLE view_copy(LIKE displayed INCLUDING ALL)")
            check("CREATE TYPE pair AS (x int, y text)")
            check("CREATE TABLE pair_copy(LIKE pair)")
            check("CREATE SEQUENCE counter")
            check("CREATE TABLE bad(LIKE counter)", "42809")
            check("DROP TYPE pair")
            check("DROP VIEW displayed")
            check("INSERT INTO view_copy VALUES (NULL,'a')")
            check("INSERT INTO pair_copy VALUES (2,'b')")
        check("SELECT a,b FROM view_copy")
        check("SELECT x,y FROM pair_copy")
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
            print(layout, len(actual), 'LIKE descriptor observations matched PostgreSQL')
