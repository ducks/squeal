"""Compare bitmap_input with PostgreSQL."""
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

        check("CREATE TABLE records(region int NOT NULL, category int NOT NULL, id int NOT NULL)")
        check("INSERT INTO records SELECT 4, 5, i FROM generate_series(1,1000) i")
        check("INSERT INTO records SELECT i, 6, 6 FROM generate_series(1,1000) i")
        check("VACUUM ANALYZE records")
        check("CREATE INDEX western ON records(category) WHERE region=4")
        check("CREATE INDEX eastern ON records(category) WHERE region=5")
        check("EXPLAIN (COSTS OFF) SELECT * FROM records WHERE (region=4 OR region=5) AND category=6")
        check("SELECT * FROM records WHERE (region=4 OR region=5) AND category=6 ORDER BY region")
        check("SELECT count(*) FROM records WHERE category=5 AND (region=4 OR region=5)")
        check("SELECT count(*) FROM records WHERE category=6 AND (region=4 OR region=6)")
        check("SELECT count(*) FROM records WHERE (region=4 OR region=5) AND category>=5")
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
        print(len(expected), 'bitmap_input observations matched PostgreSQL')


if __name__ == '__main__':
    main()
