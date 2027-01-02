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

        if not restart:
            check("CREATE SCHEMA maintenance")
            check("CREATE TABLE maintenance.sample (k int)")
            check("CREATE TABLE other_sample (k int)")
            check("INSERT INTO maintenance.sample VALUES (1), (2)")
            check("INSERT INTO other_sample VALUES (3)")
            check("CREATE INDEX sample_idx ON maintenance.sample(k)")
            check("CREATE INDEX other_idx ON other_sample(k)")

        def identity(index):
            value = rows(query(client, f"SELECT oid FROM pg_class WHERE relname='{index}'"))
            assert len(value) == 1, (index, value)
            return value[0][0]

        def storage():
            data = rows(query(client, "SELECT relname, relfilenode FROM pg_class "
                                      "WHERE relname IN ('sample','other_sample','sample_idx','other_idx')"))
            assert len(data) == 4 and all(value for _, value in data), data
            return dict(data)

        for mode in ["", "CONCURRENTLY"]:
            old_storage = storage()
            before = [identity(i) for i in ("sample_idx", "other_idx")]
            check(f"REINDEX SCHEMA {mode} maintenance")
            after = [identity(i) for i in ("sample_idx", "other_idx")]
            assert (before[0] != after[0]) == bool(mode), (before, after)
            assert before[1] == after[1]
            current = storage()
            assert {k for k in old_storage if old_storage[k] != current[k]} == {"sample_idx"}, (old_storage,current)
            check("SELECT * FROM maintenance.sample ORDER BY k")
        if not restart:
            check("CREATE ROLE observer NOLOGIN")
        for grant in [False, True]:
            if grant:
                check("GRANT USAGE ON SCHEMA pg_toast TO observer")
            check("SET SESSION ROLE observer")
            check("REINDEX SCHEMA maintenance","42501")
            check("REINDEX TABLE pg_toast.pg_toast_1262", "42501")
            check("REINDEX INDEX pg_toast.pg_toast_1262_index", "42501")
            check("RESET ROLE")
        check("REVOKE USAGE ON SCHEMA pg_toast FROM observer")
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
