"""Compare mixed_drop with PostgreSQL."""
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

        check("CREATE TEMP TABLE receipts (i int)")
        check("CREATE TEMP TABLE incoming (i int)")
        check("CREATE TABLE persistent (i int)")
        check("INSERT INTO incoming VALUES(5)")
        check("INSERT INTO persistent VALUES(11)")
        check("DROP TABLE incoming,no_such_table", "42P01")
        check("SELECT * FROM incoming")
        check("BEGIN")
        check("DROP TABLE incoming,persistent")
        check("ROLLBACK")
        check("SELECT * FROM incoming")
        check("SELECT * FROM persistent")
        check("DROP TABLE receipts,pg_temp.incoming,public.persistent")
        check("SELECT * FROM receipts","42P01")
        check("SELECT * FROM incoming","42P01")
        check("SELECT * FROM persistent","42P01")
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
        print(len(expected), 'mixed_drop observations matched PostgreSQL')


if __name__ == '__main__':
    main()
