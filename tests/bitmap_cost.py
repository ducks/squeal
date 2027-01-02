"""Compare bitmap_cost with PostgreSQL."""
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

        check("CREATE TABLE measures (x int, y int)")
        check("INSERT INTO measures SELECT i,10001-i FROM generate_series(1,10000) i")
        check("CREATE INDEX measures_x ON measures(x)")
        check("CREATE INDEX measures_y ON measures(y)")
        check("VACUUM ANALYZE measures")
        for where in ("x < 3 OR y < 5", "x < 3 OR x < 7 OR y < 5", "x < 9000 OR y < 2500"):
            check("EXPLAIN (COSTS OFF) SELECT * FROM measures WHERE " + where)
            check("SELECT count(*) FROM measures WHERE " + where)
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
        print(len(expected), 'bitmap_cost observations matched PostgreSQL')


if __name__ == '__main__':
    main()
