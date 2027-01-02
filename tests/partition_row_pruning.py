"""Compare row partition pruning with PostgreSQL."""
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


        for table, key in [("pairs", "row(x,y)::pairs"), ("whole", "whole")]:
            if not restart:
                check(f"CREATE TABLE {table}(x int,y int) PARTITION BY LIST (({key}))")
                check(f"CREATE TABLE {table}_a PARTITION OF {table} FOR VALUES IN ('(1,2)')")
                check(f"CREATE TABLE {table}_b PARTITION OF {table} FOR VALUES IN ('(2,4)','(2,)')")
                check(f"INSERT INTO {table} VALUES (1,2),(2,NULL),(2,4)")
            for record in ["(1,2)", "(2,4)", "(2,)", "(3,4)"]:
                sql = f"SELECT * FROM {table} WHERE {key} = '{record}'::{table}"
                check(sql)
                check("EXPLAIN (COSTS OFF) " + sql)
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
            print(layout, len(actual), 'row partition pruning observations matched PostgreSQL')
