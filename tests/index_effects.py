"""Compare index_effects with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, recovered=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            diagnostics = [(e['fields']['S'], e['fields']['M'], e['fields'].get('W'))
                           for e in events if e['tag'] in ('N','E')]
            results.append((sql, fields, rows(events), code, diagnostics))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not recovered:
            check("CREATE TABLE numbers(n int)")
            check("INSERT INTO numbers VALUES (7)")
            check("CREATE FUNCTION remove_key() RETURNS void LANGUAGE plpgsql AS "
                  "'BEGIN DROP INDEX IF EXISTS public.secondary; END'")
            check("CREATE FUNCTION wrap_key(int) RETURNS int LANGUAGE plpgsql IMMUTABLE AS "
                  "'BEGIN PERFORM public.remove_key(); RETURN $1; END'")
            check("CREATE INDEX wrapped ON numbers(wrap_key(n))")
            check("CREATE INDEX secondary ON numbers(n)")
            check("REINDEX TABLE CONCURRENTLY numbers", "55006")
            return results
        check("SELECT 'secondary'::regclass")
        check("REINDEX INDEX CONCURRENTLY secondary")
        check("REINDEX INDEX CONCURRENTLY wrapped")
        check("REINDEX INDEX CONCURRENTLY secondary", "42P01")
        check("DROP TABLE numbers")
        check("DROP FUNCTION wrap_key(int)")
        check("DROP FUNCTION remove_key()")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-index-effects-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, recovered=True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual += observe(server.port, recovered=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'index_effects observations matched PostgreSQL')


if __name__ == '__main__':
    main()
