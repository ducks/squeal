"""Compare point_window with PostgreSQL."""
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

        check("CREATE TABLE places(p point)")
        check("INSERT INTO places SELECT point(i, i+1) FROM generate_series(1,10000) i")
        check("INSERT INTO places VALUES (NULL),('(1,2)'),('(1,2)')")
        check("SET enable_indexscan=off")
        check("SET enable_bitmapscan=off")
        for i, predicate in enumerate(("", "WHERE p IS NOT NULL", "WHERE p <@ box '(0,0,50,50)'")):
            sql = ("SELECT row_number() OVER (ORDER BY p <-> '0,0') n, "
                   "p <-> '0,0' dist,p FROM places " + predicate)
            check(f"CREATE TEMP TABLE ranked{i} AS " + sql)
            check(f"SELECT count(*) FROM ranked{i}")
            check(f"SELECT * FROM ranked{i} ORDER BY n LIMIT 5")
            check(f"SELECT * FROM ranked{i} ORDER BY n DESC LIMIT 3")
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
        print(len(expected), 'point_window observations matched PostgreSQL')


if __name__ == '__main__':
    main()
