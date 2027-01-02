"""Compare temp_replan with PostgreSQL."""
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

        check("CREATE TEMP TABLE t(x bigint)")
        check("INSERT INTO t VALUES (42)")
        check("PREPARE all_rows AS SELECT * FROM t")
        check("PREPARE filtered(bigint) AS SELECT x FROM t WHERE x=$1")
        check("EXECUTE all_rows")
        check("DROP TABLE t")
        check("EXECUTE all_rows", "42P01")
        check("EXECUTE filtered(42)", "42P01")
        check("CREATE TEMP TABLE t(x bigint)")
        check("INSERT INTO t VALUES (43)")
        check("EXECUTE all_rows")
        check("BEGIN")
        check("ALTER TABLE t ADD COLUMN y text")
        check("SELECT * FROM t")
        check("EXECUTE filtered(43)")
        check("ROLLBACK")
        check("EXECUTE all_rows")
        check("ALTER TABLE t ADD COLUMN y text")
        check("EXECUTE all_rows", "0A000")
        check("EXECUTE filtered(43)")
        check("ALTER TABLE t DROP COLUMN y")
        check("EXECUTE all_rows")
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
        print(len(expected), 'temp_replan observations matched PostgreSQL')


if __name__ == '__main__':
    main()
