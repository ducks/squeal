"""Compare partition domain with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('H')) for e in events
                       if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE FUNCTION incr(n int) RETURNS int LANGUAGE SQL AS $$ SELECT n+1 $$")
            for table, key in [("direct", "x"), ("expr", "incr(x)")]:
                check(f"CREATE DOMAIN {table}_key AS int")
                check(f"CREATE TABLE {table}(x {table}_key, tag text) PARTITION BY RANGE({key})")
        for table in ["direct", "expr"]:
            check(f"ALTER TABLE {table} DROP COLUMN x", "42P16")
            check(f"DROP DOMAIN {table}_key", "2BP01")
            if not restart:
                check("BEGIN")
            check(f"DROP DOMAIN {table}_key CASCADE")
            if not restart:
                check("ROLLBACK")
                check(f"SELECT x FROM {table}")
            else:
                check(f"TABLE {table}", "42P01")
        if restart:
            check("DROP FUNCTION incr(int)")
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
            print(layout, len(actual), 'partition domain observations matched PostgreSQL')
