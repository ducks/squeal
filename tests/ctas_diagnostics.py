"""Compare conditional CTAS and execution plans with PostgreSQL."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("EXPLAIN (ANALYZE, COSTS OFF, SUMMARY OFF, TIMING OFF, BUFFERS OFF) CREATE TABLE picked (id) AS SELECT generate_series(4,8)")
            check("CREATE TABLE IF NOT EXISTS picked AS SELECT 1/0")
            check("CREATE TABLE picked AS SELECT 1/0 WITH NO DATA","42P07")
            check("PREPARE series AS SELECT generate_series(1,3)")
            check("EXPLAIN (ANALYZE, COSTS OFF, SUMMARY OFF, TIMING OFF, BUFFERS OFF) CREATE TABLE empty_table (i) AS EXECUTE series WITH NO DATA")
            check("EXPLAIN (ANALYZE, COSTS OFF, SUMMARY OFF, TIMING OFF) CREATE TABLE IF NOT EXISTS picked AS EXECUTE series")
            check("SELECT * FROM (SELECT 1 INTO invalid) s","42601")
            check("CREATE VIEW invalid AS SELECT 1 INTO t","0A000")
        check("SELECT * FROM picked ORDER BY id")
        check("SELECT count(*) FROM empty_table")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-ctas-diagnostics-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'ctas diagnostics observations matched PostgreSQL')


if __name__ == '__main__':
    main()
