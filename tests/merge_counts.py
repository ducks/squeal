"""Compare merge_counts with PostgreSQL."""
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

        check("CREATE TEMP TABLE products(i int, j int, k int)")
        check("INSERT INTO products SELECT a.i,b.i,a.i*b.i FROM generate_series(1,320) a(i),generate_series(1,4) b(i)")
        check("INSERT INTO products VALUES (1,1,NULL),(2,4,NULL),(NULL,3,17)")
        check("SET enable_nestloop = off")
        check("SET enable_hashjoin = off")
        check("SET enable_material = off")
        sql = ("SELECT k,count(distinct a.i),count(distinct a.j),count(distinct b.i),count(distinct b.j),count(*) "
               "FROM products a JOIN products b USING(k) GROUP BY 1 HAVING count(*)>1 "
               "ORDER BY 2 DESC, 1 DESC, 3 DESC, 4 DESC, 5 DESC, 6 DESC LIMIT 12")
        check(sql)
        check("EXPLAIN (COSTS OFF) " + sql)
        check("SET work_mem='100kB'")
        check(sql)
        check("SELECT a.k,count(distinct a.i),count(*) FROM products a JOIN products b ON a.k=b.k GROUP BY a.k ORDER BY 1 LIMIT 23")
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
        print(len(expected), 'merge_counts observations matched PostgreSQL')


if __name__ == '__main__':
    main()
