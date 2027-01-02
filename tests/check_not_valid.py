"""Check CHECK validation."""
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
            check("CREATE TABLE stock(n int)")
            check("INSERT INTO stock VALUES (-1)")
            check("ALTER TABLE stock ADD CONSTRAINT positive CHECK(n>0) NOT VALID")
            check("CREATE TABLE copied(LIKE stock INCLUDING CONSTRAINTS)")
        for table in ["stock","copied"]:
            check(f"SELECT conname,convalidated,pg_get_constraintdef(oid,true) FROM pg_constraint WHERE conrelid='{table}'::regclass")
            check(f"INSERT INTO {table} VALUES (-2)","23514")
        check("ALTER TABLE stock VALIDATE CONSTRAINT positive","23514")
        if restart:
            check("DELETE FROM stock")
            check("ALTER TABLE stock VALIDATE CONSTRAINT positive")
            check("SELECT convalidated FROM pg_constraint WHERE conrelid='stock'::regclass")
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
            print(layout, len(actual), 'CHECK validation observations matched PostgreSQL')
