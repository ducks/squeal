"""Compare row partition with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        for table, key, cast in [("pairs", "(row(x,y)::pairs)", "::pairs"), ("whole", "(whole)", "")]:
            leaf = table + "_one"
            if not restart:
                check(f"CREATE TABLE {table}(x int,y int) PARTITION BY LIST ({key})")
                check(f"INSERT INTO {table} VALUES (NULL,NULL)", "23514")
                check(f"CREATE TABLE {leaf} PARTITION OF {table} FOR VALUES IN ('(1,2)'{cast})")
                check(f"CREATE TABLE {table}_nil PARTITION OF {table} FOR VALUES IN ('(2,)'{cast})")
                check(f"INSERT INTO {table} VALUES (1,2),(2,NULL)")
                check(f"CREATE TABLE {table}_fallback PARTITION OF {table} DEFAULT")
                check(f"INSERT INTO {table} VALUES (NULL,NULL), (4,1)")
            check(f"SELECT pg_get_partkeydef('{table}'::regclass)")
            check(f"SELECT pg_get_partition_constraintdef('{leaf}'::regclass)")
            check(f"SELECT * FROM {leaf}")
            check(f"SELECT * FROM {table}_nil")
            check(f"SELECT * FROM {table}_fallback ORDER BY x")
            check(f"INSERT INTO {leaf} VALUES(1,1)", "23514")
            if restart:
                check(f"DROP TABLE {table}")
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
            print(layout, len(actual), 'row partition observations matched PostgreSQL')
