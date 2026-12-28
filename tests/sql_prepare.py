"""Compare SQL PREPARE with PostgreSQL."""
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

        view = ("SELECT name,statement,parameter_types,result_types,from_sql "
                "FROM pg_prepared_statements ORDER BY name")
        check(view)
        check("CREATE TABLE origin (id int, note text)")
        check("INSERT INTO origin VALUES (2,'two'),(7,'seven')")
        check("PREPARE p(int) AS SELECT id, note FROM origin WHERE id=$1;")
        check("PREPARE p AS SELECT 1", "42P05")
        check("EXECUTE p(7)")
        check("EXECUTE p(2::smallint)")
        check("EXECUTE p(NULL)")
        check("EXECUTE p", "42601")
        check("EXECUTE p(1,2)", "42601")
        check("PREPARE same(unknown) AS SELECT path '[(0,1),(1,2)]' = $1 AS same")
        check("EXECUTE same('((9,1),(5,3))')")
        check("EXECUTE same('[(0,0)]')")
        check("PREPARE query AS SELECT 1 AS n")
        check("PREPARE edit AS UPDATE origin SET note=$2 WHERE id=$1")
        check(view)
        check("EXECUTE query")
        check("BEGIN")
        check("EXECUTE edit(7, 'changed')")
        check("EXECUTE p(7)")
        check("ROLLBACK")
        check("EXECUTE p(7)")
        check("CREATE TEMP TABLE found AS EXECUTE p(2)")
        check("CREATE TEMP TABLE empty_result AS EXECUTE p(7) WITH NO DATA")
        check("SELECT * FROM found")
        check("SELECT * FROM empty_result")
        check("CREATE TABLE output AS EXECUTE query")
        check("SELECT * FROM output")
        with closing(NamedClient(port)) as other:
            record("peer", query(other, view))
            record("peer execute", query(other, "EXECUTE query"), "26000")
        check("DEALLOCATE PREPARE query")
        check("DEALLOCATE query", "26000")
        check("EXECUTE query", "26000")
        check("BEGIN")
        check("PREPARE persisted AS SELECT 3 AS n")
        check("ROLLBACK")
        check("EXECUTE persisted")
        check("BEGIN")
        check("DEALLOCATE persisted")
        check("ROLLBACK")
        check("EXECUTE persisted", "26000")
        check("PREPARE add_row(integer, text) AS INSERT INTO origin VALUES ($1,$2)")
        check("EXECUTE add_row(8, 'quote '' and $1')")
        check("EXECUTE p(8)")
        check("DEALLOCATE ALL")
        check(view)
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
        print(len(expected), 'SQL PREPARE observations matched PostgreSQL')


if __name__ == '__main__':
    main()
