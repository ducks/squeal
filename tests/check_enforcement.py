"""Check CHECK enforcement."""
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
            check("CREATE TABLE choices(a int CHECK(a>0) ENFORCED PRIMARY KEY,b int CONSTRAINT small CHECK(b<10) NOT ENFORCED)")
            check("CREATE TABLE replica(LIKE choices INCLUDING CONSTRAINTS)")
            check("CREATE TABLE inheritor() INHERITS(choices)")
        for table in ["choices","replica","inheritor"]:
            check(f"SELECT conname,conenforced,convalidated,pg_get_constraintdef(oid,true) FROM pg_constraint WHERE conrelid='{table}'::regclass AND contype='c' ORDER BY conname")
            check(f"INSERT INTO {table} VALUES (0,22)", "23514")
            check(f"INSERT INTO {table} VALUES ({2 if restart else 1},22)")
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
            print(layout, len(actual), 'CHECK enforcement observations matched PostgreSQL')
