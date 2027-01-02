"""Compare mcv_statistics with PostgreSQL."""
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

        check("CREATE TABLE locations(a int,b int,c int)")
        check("INSERT INTO locations VALUES(1,1,2),(1,1,2),(2,1,1),(NULL,1,3)")
        check("CREATE STATISTICS by_pair (mcv) ON b,a FROM locations")
        check("CREATE STATISTICS by_other (mcv) ON b,c FROM locations")
        projection = """SELECT stxname,stxrelid::regclass,stxkeys,stxkind,
                        pg_get_statisticsobjdef_columns(oid) AS cols
                        FROM pg_statistic_ext ORDER BY stxname"""
        check(projection)
        check("ANALYZE locations")
        check(projection)
        check("CREATE STATISTICS by_pair (mcv) ON a,b FROM locations","42710")
        check("CREATE STATISTICS missing (mcv) ON a,z FROM locations","42703")
        check("CREATE STATISTICS repeated (mcv) ON b,b FROM locations","42701")
        check("BEGIN")
        check("DROP STATISTICS by_pair")
        check(projection)
        check("ROLLBACK")
        check(projection)
        check("DROP TABLE locations")
        check(projection)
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
        print(len(expected), 'mcv_statistics observations matched PostgreSQL')


if __name__ == '__main__':
    main()
