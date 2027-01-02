"""Compare temp_sequence with PostgreSQL."""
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

        check("CREATE SEQUENCE counter START 51")
        check("SELECT nextval('counter')")
        check("CREATE TEMP SEQUENCE counter START 4 INCREMENT 2")
        check("SELECT currval('counter')", "55000")
        check("SELECT nextval('counter')")
        check("SELECT currval('pg_temp.counter')")
        check("SELECT lastval()")
        check("BEGIN")
        check("SELECT nextval('counter')")
        check("SAVEPOINT marked")
        check("SELECT nextval('counter')")
        check("ROLLBACK TO marked")
        check("SELECT nextval('counter')")
        check("ROLLBACK")
        check("SELECT nextval('counter')")
        check("SELECT setval('counter',30,false)")
        check("SELECT nextval('counter')")
        check("SELECT nextval('public.counter')")
        check("SELECT currval('counter')")
        check("DROP SEQUENCE counter")
        check("SELECT nextval('counter')")
        check("CREATE TEMP SEQUENCE counter")
        check("SELECT currval('counter')", "55000")
        check("SELECT nextval('counter')")
        check("DROP SEQUENCE pg_temp.counter")
        check("DROP SEQUENCE counter")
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
        print(len(expected), 'temp_sequence observations matched PostgreSQL')


if __name__ == '__main__':
    main()
