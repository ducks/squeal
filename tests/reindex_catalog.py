"""Check catalog reindex diagnostics."""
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

        for target in ["TABLE CONCURRENTLY pg_class", "INDEX CONCURRENTLY pg_class_oid_index",
                       "TABLE CONCURRENTLY pg_toast.pg_toast_1262",
                       "INDEX CONCURRENTLY pg_toast.pg_toast_1262_index",
                       "SYSTEM CONCURRENTLY postgres", "(CONCURRENTLY) SYSTEM postgres",
                       "(CONCURRENTLY) SYSTEM", "DATABASE no_such_database",
                       "(CONCURRENTLY) TABLE pg_catalog.pg_proc"]:
            check("REINDEX " + target, "0A000")
        check("REINDEX SCHEMA no_such_schema", "3F000")
        check("REINDEX SCHEMA CONCURRENTLY pg_catalog")
        for statement in ["REINDEX SCHEMA pg_catalog", "REINDEX TABLE CONCURRENTLY pg_class"]:
            check("BEGIN")
            check(statement, "25001")
            check("ROLLBACK")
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
            print(layout, len(actual), 'catalog reindex observations matched PostgreSQL')
