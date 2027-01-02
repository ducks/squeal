"""Check merged inherited CHECK."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] in ('N','E')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE source(k int CHECK(k>0), v int CHECK(v<5) NOT ENFORCED)")
            check("CREATE TABLE merged(LIKE source INCLUDING CONSTRAINTS) INHERITS(source)")
            check("CREATE TABLE child() INHERITS(source)")
            check("INSERT INTO merged VALUES (3,9)")
        for table in ["merged","child"]:
            check(f"SELECT conname,conislocal,coninhcount FROM pg_constraint WHERE conrelid='{table}'::regclass ORDER BY conname")
            check(f"INSERT INTO {table} VALUES (0,1)", "23514")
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
            print(layout, len(actual), 'merged inherited CHECK observations matched PostgreSQL')
