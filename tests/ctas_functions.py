"""Compare utility commands in SQL and anonymous functions with PostgreSQL."""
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
            check("CREATE TABLE records (x int)")
            check("INSERT INTO records VALUES (11),(22)")
            check("CREATE FUNCTION snapshot() RETURNS void AS $$CREATE TABLE dest AS SELECT * FROM records;$$ LANGUAGE SQL")
            check("BEGIN")
            check("SELECT snapshot()")
            check("ROLLBACK")
            check("SELECT count(*) FROM dest","42P01")
            check("DO $$ BEGIN EXECUTE 'CREATE TABLE first_attempt AS SELECT 1'; EXECUTE 'CREATE TABLE records AS SELECT 1'; END $$","42P07")
            check("SELECT * FROM first_attempt","42P01")
            check("DO $$ BEGIN EXECUTE 'EXPLAIN ANALYZE SELECT * INTO sample FROM records'; EXECUTE 'EXPLAIN ANALYZE CREATE TABLE shape AS SELECT * FROM records WITH NO DATA'; END $$")
        else:
            check("SELECT snapshot() as result")
            check("SELECT * FROM dest ORDER BY x")
            check("SELECT snapshot()", "42P07")
        check("SELECT * FROM sample ORDER BY x")
        check("SELECT count(*) FROM shape")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-ctas-functions-') as temp:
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
        print(len(expected), 'ctas functions observations matched PostgreSQL')


if __name__ == '__main__':
    main()
