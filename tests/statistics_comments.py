"""Check statistics comments."""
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
            check("CREATE TABLE data(a int,b text)")
            check("CREATE STATISTICS combined ON a,b FROM data")
            check("CREATE STATISTICS expr ON (a || b) FROM data")
            check("COMMENT ON STATISTICS combined IS 'pair'")
            check("COMMENT ON STATISTICS expr IS 'expression'")
            check("CREATE TABLE copied(LIKE data INCLUDING ALL)")
            check("CREATE TABLE plain(LIKE data INCLUDING STATISTICS)")
            check("DROP TABLE data")
        def inspect():
            check("SELECT s.stxname, objsubid, description FROM pg_description, pg_statistic_ext s WHERE classoid = 'pg_statistic_ext'::regclass AND objoid = s.oid ORDER BY s.stxname")
        inspect()
        if restart:
            check("COMMENT ON STATISTICS copied_expr_stat IS NULL")
            inspect()
            check("DROP STATISTICS copied_a_b_stat")
            inspect()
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
            print(layout, len(actual), 'statistics comments observations matched PostgreSQL')
