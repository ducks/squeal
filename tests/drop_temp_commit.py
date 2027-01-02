"""Check temporary commit actions."""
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

        check("CREATE TEMP TABLE fleeting (v int) ON COMMIT DROP")
        check("SELECT * FROM fleeting", "42P01")
        check("BEGIN")
        check("CREATE TEMP TABLE fleeting(v int) ON COMMIT DROP")
        check("CREATE INDEX temp_key ON fleeting(v)")
        check("INSERT INTO fleeting VALUES (2)")
        check("SELECT * FROM fleeting")
        check("SAVEPOINT before_drop")
        check("DROP TABLE fleeting")
        check("ROLLBACK TO before_drop")
        check("COMMIT")
        check("SELECT * FROM fleeting", "42P01")
        check("BEGIN")
        check("CREATE TEMP TABLE fleeting(v int) ON COMMIT DROP")
        check("DROP TABLE fleeting")
        check("CREATE TEMP TABLE fleeting(v int) ON COMMIT PRESERVE ROWS")
        check("CREATE INDEX temp_key ON fleeting(v)")
        check("INSERT INTO fleeting VALUES (3)")
        check("COMMIT")
        check("SELECT * FROM fleeting")
        check("BEGIN")
        check("CREATE TEMP TABLE abandoned(v int) ON COMMIT DROP")
        check("CREATE INDEX CONCURRENTLY abandoned_idx ON abandoned(v)", "25001")
        check("COMMIT")
        check("SELECT * FROM abandoned", "42P01")
        check("CREATE TABLE invalid_action ON COMMIT DROP AS SELECT 8 AS n", "42P16")
        check("BEGIN")
        check("CREATE TEMP TABLE brief(n) ON COMMIT DELETE ROWS AS SELECT 37")
        check("CREATE TEMP TABLE gone ON COMMIT DROP AS SELECT 13 AS n")
        check("SELECT * FROM brief")
        check("SELECT * FROM gone")
        check("CREATE TEMP TABLE IF NOT EXISTS brief ON COMMIT DROP AS SELECT 99 AS n")
        check("COMMIT")
        check("SELECT * FROM brief")
        check("SELECT * FROM gone", "42P01")
        check("BEGIN")
        check("CREATE TEMP TABLE gone(n) ON COMMIT DROP AS SELECT 1 WITH NO DATA")
        check("SELECT * FROM gone")
        check("ROLLBACK")
        check("SELECT * FROM gone", "42P01")
        check("CREATE TEMP TABLE gone ON COMMIT PRESERVE ROWS AS SELECT 22 AS n")
        check("SELECT * FROM gone")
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
            print(layout, len(actual), 'temporary commit observations matched PostgreSQL')
