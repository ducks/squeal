"""Check index column option errors."""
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
            check("CREATE TABLE mixed(a integer)")
            check("CREATE INDEX idx ON mixed(a)")
            check("CREATE TABLE parts(a integer) PARTITION BY RANGE(a)")
            check("CREATE INDEX ixp ON parts(a)")
        for name in ["idx","ixp","mixed","nosuch"]:
            check(f"ALTER INDEX {name} ALTER COLUMN z SET (n_distinct=100)",
                  "42P01" if name=="nosuch" else "42809")
        for name in ["idx","ixp"]:
            check(f"ALTER INDEX {name} ALTER a SET (n_distinct=-0.5)", "42809")
            check(f"SELECT pg_get_indexdef('{name}'::regclass)")
            check(f"SELECT attstattarget FROM pg_attribute WHERE attrelid='{name}'::regclass AND attnum=1")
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
            print(layout, len(actual), 'index column option observations matched PostgreSQL')
