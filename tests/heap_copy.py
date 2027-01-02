"""Compare heap_copy with PostgreSQL."""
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

        check("CREATE TABLE cloud (pt point)")
        check("INSERT INTO cloud SELECT '(1,2)'::point FROM generate_series(1,11000)")
        check("INSERT INTO cloud VALUES (NULL),('(3,4)')")
        check("CREATE TABLE duplicate AS SELECT * FROM cloud")
        check("CREATE TEMP TABLE local_data (p) AS SELECT * FROM cloud")
        check("CREATE TABLE omitted AS SELECT * FROM cloud WITH NO DATA")
        check("DROP TABLE cloud")
        check("SELECT count(*) FROM duplicate")
        check("SELECT count(*) FROM local_data")
        check("SELECT count(*) FROM omitted")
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
        print(len(expected), 'heap_copy observations matched PostgreSQL')


if __name__ == '__main__':
    main()
