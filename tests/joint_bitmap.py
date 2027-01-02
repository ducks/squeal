"""Compare joint_bitmap with PostgreSQL."""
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

        check("CREATE TABLE records(region int NOT NULL, category int NOT NULL, id int NOT NULL)")
        check("INSERT INTO records SELECT 4, 5, i FROM generate_series(1,1000) i")
        check("INSERT INTO records SELECT i, 6, 6 FROM generate_series(1,1000) i")
        check("VACUUM ANALYZE records")
        check("CREATE INDEX region_category ON records(region,category)")
        check("CREATE INDEX category_id ON records(category,id)")
        check("CREATE STATISTICS region_category_stats (mcv) ON category,region FROM records")
        check("CREATE STATISTICS category_id_stats (mcv) ON category,id FROM records")
        check("ANALYZE records")
        statement = "SELECT * FROM records WHERE region=4 AND (category=5 OR category=6) AND id=6"
        check("EXPLAIN (COSTS OFF) " + statement)
        check(statement)
        check("INSERT INTO records VALUES (4,5,8),(4,6,5),(7,5,6),(4,6,6)")
        check(statement)
        check(statement.replace("*","count(*)"))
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
        print(len(expected), 'joint_bitmap observations matched PostgreSQL')


if __name__ == '__main__':
    main()
