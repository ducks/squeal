"""Compare prepared_sequence with PostgreSQL."""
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

        check("CREATE TEMP SEQUENCE counter START 4")
        check("PREPARE advance AS SELECT nextval('counter')")
        check("EXECUTE advance")
        check("EXECUTE advance")
        check("DROP SEQUENCE counter")
        check("EXECUTE advance","42P01")
        check("CREATE TEMP SEQUENCE counter START 321")
        check("EXECUTE advance")
        check("SELECT currval('counter')")
        check("DROP SEQUENCE counter")
        check("CREATE SEQUENCE counter START 43")
        check("EXECUTE advance")
        check("PREPARE fixed AS SELECT nextval('public.counter')")
        check("EXECUTE fixed")
        check("CREATE TEMP SEQUENCE counter START 77")
        check("EXECUTE advance")
        check("EXECUTE fixed")
        check("DROP SEQUENCE counter")
        check("DROP SEQUENCE counter")
        check("CREATE SEQUENCE counter START 93")
        check("EXECUTE fixed")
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
        print(len(expected), 'prepared_sequence observations matched PostgreSQL')


if __name__ == '__main__':
    main()
