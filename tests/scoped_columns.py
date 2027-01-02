"""Compare scoped_columns with PostgreSQL."""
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
            notices = [e['fields']['M'] for e in events if e['tag'] == 'N']
            results.append((sql, fields, rows(events), code, notices))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE SCHEMA east CREATE TABLE info(a int)")
        check("CREATE SCHEMA west CREATE TABLE info(a int)")
        check("INSERT INTO east.info VALUES (1)")
        check("INSERT INTO west.info VALUES (2)")
        check("SET search_path TO east,west")
        check("ALTER TABLE info ADD COLUMN title text")
        check("SELECT * FROM east.info ORDER BY a")
        check("SELECT * FROM west.info")
        check("SET search_path TO west")
        check("ALTER TABLE east.info ADD COLUMN total float8")
        check("INSERT INTO east.info VALUES (3,'sum',4.5)")
        check("SELECT * FROM east.info ORDER BY a")
        check("SELECT * FROM info")
        check("DROP SCHEMA east CASCADE")
        check("DROP SCHEMA west CASCADE")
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
        print(len(expected), 'scoped_columns observations matched PostgreSQL')


if __name__ == '__main__':
    main()
