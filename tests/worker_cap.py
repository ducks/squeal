"""Compare worker_cap with PostgreSQL."""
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

        check("SHOW max_parallel_workers")
        check("SET max_parallel_workers = 0")
        check("SHOW max_parallel_workers_per_gather")
        check("SHOW max_parallel_maintenance_workers")
        check("SELECT current_setting('max_parallel_workers')")
        check("BEGIN")
        check("SET LOCAL max_parallel_workers = 1024")
        check("SHOW max_parallel_workers")
        check("COMMIT")
        check("SHOW max_parallel_workers")
        check("SET max_parallel_workers = 1025", "22023")
        check("RESET max_parallel_workers")
        check("SHOW max_parallel_workers")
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
        print(len(expected), 'worker_cap observations matched PostgreSQL')


if __name__ == '__main__':
    main()
