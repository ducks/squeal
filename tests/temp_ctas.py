"""Compare temp ctas with PostgreSQL."""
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

        check("CREATE TABLE origin (id int)")
        check("BEGIN")
        check("INSERT INTO origin VALUES (2),(7)")
        check("CREATE TEMP TABLE a(x) AS SELECT id+1 FROM origin")
        check("SAVEPOINT s")
        check("CREATE TEMP TABLE b AS SELECT x FROM a")
        check("SELECT * FROM b ORDER BY x")
        check("ROLLBACK TO s")
        check("CREATE TEMP TABLE b AS SELECT x FROM a WITH NO DATA")
        check("SELECT * FROM b")
        check("COMMIT")
        check("SELECT * FROM a ORDER BY x")
        check("CREATE TEMP TABLE c AS SELECT 1 AS id")
        check("SELECT * FROM c")
        check("CREATE TEMP TABLE bad AS SELECT 1/(id-2) AS n FROM origin", '22012')
        check("CREATE TEMP TABLE bad AS SELECT 3 AS n")
        with closing(NamedClient(port)) as other:
            record("peer", query(other, "SELECT * FROM a"), '42P01')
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
        print(len(expected), 'temp ctas observations matched PostgreSQL')


if __name__ == '__main__':
    main()
