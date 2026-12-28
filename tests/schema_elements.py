"""Compare schema elements with PostgreSQL."""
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

        check("CREATE ROLE schema_builder")
        check("CREATE SCHEMA app AUTHORIZATION schema_builder CREATE TABLE wrong.t(id int)", '42P15')
        check("SELECT nspname FROM pg_namespace WHERE nspname='app'")
        check("CREATE SCHEMA app AUTHORIZATION schema_builder CREATE TABLE app.t(id int, note text)")
        check("SELECT id,note FROM app.t")
        read = ("SELECT c.relname,a.attname,a.attnum FROM pg_class c "
                "JOIN pg_namespace n ON n.oid=c.relnamespace "
                "JOIN pg_attribute a ON a.attrelid=c.oid "
                "WHERE n.nspname='app' AND a.attnum>0 ORDER BY a.attnum")
        check(read)
        check("DROP ROLE schema_builder", '2BP01')
        check("BEGIN")
        check("DROP SCHEMA app CASCADE")
        check(read)
        check("ROLLBACK")
        check(read)
        check("DROP SCHEMA app CASCADE")
        check("DROP ROLE schema_builder")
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
        print(len(expected), 'schema elements observations matched PostgreSQL')


if __name__ == '__main__':
    main()
