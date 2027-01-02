"""Check B-tree item grouping options."""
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
            check("CREATE TABLE nullable_keys(k int,t text)")
            check("INSERT INTO nullable_keys VALUES (NULL,''),(1,NULL)")
            check("BEGIN")
            check("INSERT INTO nullable_keys VALUES (NULL,'')")
            check("CREATE UNIQUE INDEX failed_keys ON nullable_keys(k,t) NULLS NOT DISTINCT", "23505")
            check("ROLLBACK")
            check("CREATE UNIQUE INDEX nullable_idx ON nullable_keys(k,t) NULLS NOT DISTINCT")
            check("CREATE TABLE samples(a int,b int)")
            check("INSERT INTO samples VALUES (1,1),(2,1),(3,2),(4,2)")
            for option in ["deduplicate_items=maybe","deduplicate_items=on,deduplicate_items=off"]:
                check(f"CREATE INDEX failed ON samples(b) WITH ({option})","22023")
            check("CREATE INDEX grouped ON samples(b) WITH (deduplicate_items=on,fillfactor=80)")
            check("CREATE INDEX separate ON samples(b) WITH (deduplicate_items=off)")
            check("CREATE UNIQUE INDEX single ON samples(a) WITH (deduplicate_items=off)")
            check("CREATE UNIQUE INDEX forced ON samples(a) WITH (deduplicate_items=on)")
        check("INSERT INTO nullable_keys VALUES (1,NULL)", "23505")
        check("INSERT INTO nullable_keys VALUES (NULL,'')", "23505")
        for name in ["single","forced","grouped","separate"]:
            check(f"SELECT pg_get_indexdef('{name}'::regclass),reloptions FROM pg_class WHERE relname='{name}'")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SELECT a FROM samples WHERE b=2 ORDER BY a")
        if restart:
            check("DROP INDEX grouped")
            check("INSERT INTO samples VALUES (5,2)")
            check("SELECT a FROM samples WHERE b=2 ORDER BY a")
            check("DROP INDEX forced")
            check("INSERT INTO samples VALUES (5,3)", "23505")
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
            print(layout, len(actual), 'B-tree grouping observations matched PostgreSQL')
