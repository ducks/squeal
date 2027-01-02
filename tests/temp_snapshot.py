"""Compare temp_snapshot with PostgreSQL."""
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

        check("CREATE TEMP TABLE holdings(i int,label text) ON COMMIT PRESERVE ROWS")
        check("INSERT INTO holdings VALUES(1,'yes'),(2,'no')")
        check("CREATE INDEX holdings_ix ON holdings(label)")
        check("CREATE TEMP TABLE moving(i int,label text) ON COMMIT DELETE ROWS")
        check("INSERT INTO moving VALUES(3,'other')")
        check("CREATE INDEX moving_ix ON moving(label)")

        statement = """CREATE TABLE captured AS SELECT oid,relname,relfilenode,relkind,reltoastrelid
                        FROM pg_class WHERE relname IN ('holdings_ix','moving_ix')"""
        check("BEGIN")
        check(statement)
        check("SELECT relname,relkind FROM captured ORDER BY 1")
        check("ROLLBACK")
        check("SELECT * FROM captured","42P01")
        check(statement)
        check("SELECT relname,relkind FROM captured ORDER BY 1")
        check("DROP TABLE holdings,moving")
        check("SELECT relname,relkind FROM captured ORDER BY 1")
        check("DROP TABLE captured")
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
        print(len(expected), 'temp_snapshot observations matched PostgreSQL')


if __name__ == '__main__':
    main()
