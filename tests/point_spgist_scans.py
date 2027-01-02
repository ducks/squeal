"""Compare point_spgist_scans with PostgreSQL."""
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

        check("SET enable_seqscan=off")
        for name, cls in [('quads',''), ('kd',' kd_point_ops')]:
            check(f"CREATE TABLE {name} (p point)")
            check(f"INSERT INTO {name} SELECT point(i,100-i) FROM generate_series(1,100) i")
            check(f"INSERT INTO {name} VALUES (NULL),(NULL),('(50,50)'),('(50.0000001,50)')")
            check(f"CREATE INDEX {name}_idx ON {name} USING spgist(p{cls})")
            for bitmap in (False, True):
                check(f"SET enable_indexscan = {not bitmap}")
                check(f"SET enable_bitmapscan = {bitmap}")
                for predicate in ("p IS NULL", "p IS NOT NULL", "p <@ box '(20,20,80,80)'", "box '(20,20,80,80)' @> p",
                                  "p << '(50,50)'", "p |>> '(50,50)'", "p ~= '(50,50)'"):
                    sql = f"SELECT count(*) FROM {name} WHERE " + predicate
                    check(sql)
                    check("EXPLAIN (COSTS OFF) " + sql)
                check(f"EXPLAIN (COSTS OFF) SELECT count(*) FROM {name}")
                check(f"SELECT count(*) FROM {name}")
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
        print(len(expected), 'point_spgist_scans observations matched PostgreSQL')


if __name__ == '__main__':
    main()
