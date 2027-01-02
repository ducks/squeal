"""Compare parameter_or with PostgreSQL."""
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
        check("CREATE INDEX records_region ON records(region,category)")
        check("CREATE INDEX records_category ON records(category,id)")
        check("ANALYZE records")
        check("EXPLAIN (COSTS OFF) SELECT * FROM records x,records y WHERE x.region=y.category OR x.region=5")
        check("CREATE TABLE probes(key int)")
        check("INSERT INTO probes VALUES (5),(6),(NULL),(6)")
        check("SELECT y.key, x.region, x.id FROM records x,probes y WHERE x.region=y.key OR x.region=5")
        sql, fields, values, code = results[-1]
        results[-1] = (sql, fields, sorted(values,key=str), code)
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
        print(len(expected), 'parameter_or observations matched PostgreSQL')


if __name__ == '__main__':
    main()
