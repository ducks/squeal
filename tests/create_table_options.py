"""Compare table persistence and partition options with PostgreSQL."""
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

        if not restart:
            check("CREATE UNLOGGED TABLE public.scratch (n integer)")
        check("SELECT relpersistence FROM pg_class WHERE relname='scratch'")
        check("CREATE UNLOGGED TABLE pg_temp.invalid (n int)", "42P16")
        check("CREATE TEMP TABLE public.invalid (n int)", "42P16")
        check("CREATE TABLE pg_temp.transient (id int)")
        check("INSERT INTO transient VALUES (4)")
        check("SELECT * FROM transient")
        check("CREATE TABLE invalid(x int) INHERITS (scratch) PARTITION BY LIST(x)", "42P17")
        check("CREATE TABLE invalid(x int, y int) PARTITION BY LIST(x,y)", "42P17")
        check("CREATE TABLE invalid(x int) PARTITION BY bogus(x)", "22023")
        check("CREATE TABLE invalid(x int) PARTITION BY RANGE(x,y)", "42703")
        check("CREATE TABLE invalid(x int) PARTITION BY HASH(ctid)", "42P17")
        check("CREATE TABLE invalid(x int) PARTITION BY LIST(tableoid)", "42P17")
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
            print(layout, len(actual), 'table definition observations matched PostgreSQL')
