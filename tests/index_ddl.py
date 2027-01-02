"""Compare index_ddl with PostgreSQL."""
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

        check("CREATE TABLE numbers(n int)")
        check("INSERT INTO numbers VALUES (7)")
        check("CREATE FUNCTION remove_key() RETURNS void LANGUAGE plpgsql AS "
              "'BEGIN DROP INDEX IF EXISTS public.secondary; END'")
        check("CREATE FUNCTION wrap_key(int) RETURNS int LANGUAGE plpgsql IMMUTABLE AS "
              "'BEGIN PERFORM public.remove_key(); RETURN $1; END'")
        check("CREATE INDEX secondary ON numbers(n)")
        check("BEGIN")
        check("SELECT wrap_key(8)")
        check("DROP INDEX secondary", "42704")
        check("ROLLBACK")
        check("SELECT remove_key()")
        check("SELECT wrap_key(12)")
        check("DROP FUNCTION wrap_key(int)")
        check("DROP FUNCTION remove_key()")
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
        print(len(expected), 'index_ddl observations matched PostgreSQL')


if __name__ == '__main__':
    main()
