"""Compare plan_mode with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SHOW plan_cache_mode")
        check("SET plan_cache_mode = unsupported", "22023")
        check("CREATE TABLE readings(v int)")
        check("INSERT INTO readings SELECT 42 FROM generate_series(1,1000) UNION ALL SELECT 43")
        check("CREATE INDEX ON readings(v)")
        check("ANALYZE readings")
        prepare = "PREPARE observe(int) AS SELECT count(*) FROM readings WHERE v=$1"
        counters = "SELECT name, generic_plans, custom_plans FROM pg_prepared_statements"
        explain = "EXPLAIN (COSTS OFF) EXECUTE observe(43)"
        check(prepare)
        check(explain)
        check("BEGIN")
        check("SET LOCAL plan_cache_mode TO force_generic_plan")
        check(explain)
        check("EXECUTE observe(43)")
        check("ROLLBACK")
        check("SHOW plan_cache_mode")
        check(counters)
        for _ in range(5):
            check("EXECUTE observe(42)")
            check(counters)
        check(explain)
        check("SET plan_cache_mode = force_custom_plan")
        check(explain)
        check(counters)
        check("RESET plan_cache_mode")
        check("DEALLOCATE observe")
        check(prepare)
        for _ in range(7):
            check("EXECUTE observe(43)")
        check(counters)
        check(explain)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'plan_mode observations matched PostgreSQL')


if __name__ == '__main__':
    main()
