"""Check concatenation index keys."""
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

        for table, key in [("pairs","textcat(a,b)"), ("pairs2","(a || b) text_ops")]:
            name = table + "_index"
            if not restart:
                check(f"CREATE TABLE {table}(a text, b text)")
                check(f"INSERT INTO {table} VALUES ('a','bc'),('abc',NULL),(NULL,'abc')")
                check("BEGIN")
                check(f"INSERT INTO {table} VALUES ('ab','c')")
                check(f"CREATE UNIQUE INDEX {name} ON {table} ({key})","23505")
                check("ROLLBACK")
                check(f"CREATE UNIQUE INDEX {name} ON {table} ({key})")
            check(f"SELECT pg_get_indexdef('{name}'::regclass)")
            check(f"SELECT pg_get_indexdef('{name}'::regclass,1,true)")
            check(f"SELECT pg_get_indexdef('{name}'::regclass,0,true)")
            check(f"SELECT attname,atttypid FROM pg_attribute WHERE attrelid='{name}'::regclass AND attnum>0")
            check(f"INSERT INTO {table} VALUES ('ab','c')","23505")
            check(f"INSERT INTO {table} VALUES ('abc',NULL)")
            check("BEGIN")
            check(f"UPDATE {table} SET b='' WHERE a='abc'","23505")
            check("ROLLBACK")
            check(f"SELECT a,b FROM {table} ORDER BY a,b")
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
            print(layout, len(actual), 'concatenation observations matched PostgreSQL')
