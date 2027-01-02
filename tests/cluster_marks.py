"""Check clustering preferences through rebuild, rollback and restart."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        marks = ("SELECT indexrelid::regclass,indisclustered FROM pg_index "
                 "WHERE indrelid='items'::regclass ORDER BY indexrelid")
        if not restart:
            check("CREATE TABLE items (k int PRIMARY KEY, n int)")
            check("CREATE INDEX by_n ON items(n)")
            check("ALTER TABLE items CLUSTER ON by_n")
            check(marks)
            check("REINDEX TABLE CONCURRENTLY items")
            check(marks)
            check("BEGIN")
            check("ALTER TABLE items CLUSTER ON items_pkey")
            check(marks)
            check("ROLLBACK")
            check("ALTER TABLE items CLUSTER ON missing", "42704")
            check("ALTER TABLE items SET (fillfactor=75)")
        else:
            check(marks)
            check("ALTER TABLE items SET WITHOUT CLUSTER")
            check(marks)
            check("ALTER TABLE items CLUSTER ON by_n")
            check("DROP INDEX by_n")
            check("CREATE INDEX by_n ON items(n)")
            check(marks)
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
            print(layout, len(actual), 'cluster mark observations matched PostgreSQL')
