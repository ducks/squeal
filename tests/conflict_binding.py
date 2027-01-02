"""Compare conflict name binding with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('P')) for e in events
                       if e['tag'] == 'E' and code in ('42703', '42P10')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(key int,data text)")
            check("INSERT INTO items VALUES(1)")
        insert = "INSERT INTO items VALUES(1) ON CONFLICT(key) DO UPDATE SET data="
        for field in ("ctid", "xmin", "tableoid", "no_such_column"):
            check(insert + "excluded." + field + "::text", "42703")
        check(insert + "excluded.data WHERE excluded.ctid IS NULL", "42703")
        check("EXPLAIN (COSTS OFF) " + insert + "excluded.xmax::text", "42703")
        if not restart:
            check(insert + "excluded.data", "42P10")
            check("CREATE UNIQUE INDEX ON items(key)")
        else:
            check(insert + "excluded.data RETURNING *")
            check("DROP TABLE items")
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
            print(layout, len(actual), 'conflict binding observations matched PostgreSQL')
