"""Compare mixed joins with PostgreSQL."""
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

        check("CREATE TABLE shared_rows(n int, id int)")
        check("INSERT INTO shared_rows VALUES (1,1),(2,2)")
        check("CREATE TEMP TABLE local_rows AS SELECT * FROM shared_rows")
        sql = ("SELECT a.id, b.id FROM shared_rows a FULL JOIN local_rows b "
               "ON a.n=b.n AND a.id=b.id ORDER BY 1,2")
        check(sql)
        check("BEGIN")
        check("INSERT INTO shared_rows VALUES (3,3)")
        check("INSERT INTO local_rows VALUES (4,4)")
        check(sql)
        check("ROLLBACK")
        check(sql)
        check("SELECT * FROM local_rows JOIN public.shared_rows ON local_rows.id=shared_rows.id ORDER BY 1")
        check("CREATE TEMP TABLE shared_rows(n int, id int)")
        check(sql)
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
        print(len(expected), 'mixed joins observations matched PostgreSQL')


if __name__ == '__main__':
    main()
