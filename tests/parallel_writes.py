"""Compare parallel writes with PostgreSQL."""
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

        check("CREATE TABLE input_data(v text)")
        check("INSERT INTO input_data SELECT repeat('x', i % 10) FROM generate_series(1,500) i")
        check("BEGIN")
        for name, value in [("parallel_setup_cost",0),("parallel_tuple_cost",0),
                            ("min_parallel_table_scan_size",0),("max_parallel_workers_per_gather",4)]:
            check(f"SET LOCAL {name}={value}")
            check(f"SHOW {name}")
        source = "SELECT length(v) FROM input_data GROUP BY length(v)"
        check("CREATE TABLE dest AS " + source)
        check("SELECT * FROM dest ORDER BY length")
        check("SELECT length(v) INTO dest2 FROM input_data GROUP BY length(v)")
        check("SELECT * FROM dest2 ORDER BY length")
        check("CREATE MATERIALIZED VIEW snapshot AS " + source)
        check("CREATE UNIQUE INDEX snapshot_key ON snapshot(length)")
        check("INSERT INTO input_data VALUES ('abcdefghijklmn')")
        check("REFRESH MATERIALIZED VIEW CONCURRENTLY snapshot")
        check("SELECT * FROM snapshot ORDER BY length")
        check("ROLLBACK")
        check("SHOW parallel_setup_cost")
        check("SHOW min_parallel_table_scan_size")
        check("CREATE MATERIALIZED VIEW snapshot AS " + source)
        check("REFRESH MATERIALIZED VIEW CONCURRENTLY snapshot","55000")
        check("DROP MATERIALIZED VIEW snapshot")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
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
        print(len(expected), 'parallel writes observations matched PostgreSQL')


if __name__ == '__main__':
    main()
