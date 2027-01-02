"""Compare return_from with PostgreSQL."""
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

        check("CREATE TEMP VIEW feed AS SELECT 3+4 AS value")
        check("CREATE FUNCTION current_feed() RETURNS int AS $$BEGIN RETURN value FROM feed; END;$$ LANGUAGE plpgsql")
        check("SELECT current_feed()")
        check("CREATE OR REPLACE TEMP VIEW feed AS SELECT 12 AS value")
        check("SELECT current_feed() AS number")
        check("BEGIN")
        check("CREATE OR REPLACE TEMP VIEW feed AS SELECT 22 AS value")
        check("SELECT current_feed()")
        check("ROLLBACK")
        check("SELECT current_feed()")
        check("CREATE TABLE records(x int)")
        check("CREATE FUNCTION low_record() RETURNS int AS $$BEGIN RETURN x FROM records ORDER BY x LIMIT 1; END$$ LANGUAGE plpgsql")
        check("SELECT low_record()")
        check("INSERT INTO records VALUES (42),(11)")
        check("SELECT low_record()")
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
        print(len(expected), 'return_from observations matched PostgreSQL')


if __name__ == '__main__':
    main()
