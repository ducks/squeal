"""Compare local_sql with PostgreSQL."""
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

        check("CREATE FUNCTION accumulate(int) RETURNS int LANGUAGE plpgsql AS $$ "
              "DECLARE value int; BEGIN CREATE TEMP TABLE localbuf(n int); "
              "INSERT INTO localbuf VALUES ($1),(3); INSERT INTO localbuf VALUES (7); "
              "SELECT sum(n) INTO value FROM localbuf; DROP TABLE localbuf; "
              "RETURN value; END $$")
        check("SELECT accumulate(5)")
        check("SELECT accumulate(9)")
        check("SELECT accumulate(NULL)")
        check("CREATE TABLE localbuf(n int)")
        check("INSERT INTO localbuf VALUES (88)")
        check("SELECT accumulate(35)")
        check("SELECT n FROM localbuf")
        check("BEGIN")
        check("SELECT accumulate(100)")
        check("SELECT accumulate(12)")
        check("ROLLBACK")
        check("SELECT n FROM localbuf")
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
        print(len(expected), 'local_sql observations matched PostgreSQL')


if __name__ == '__main__':
    main()
