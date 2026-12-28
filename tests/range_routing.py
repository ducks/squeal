"""Compare range partition routing with PostgreSQL."""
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
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag']=='C'], code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)


        check("CREATE TABLE data_r (n int) PARTITION BY RANGE (n)")
        check("CREATE TABLE data_r1 PARTITION OF data_r FOR VALUES FROM (-6) TO (0)")
        check("CREATE TABLE data_r2 PARTITION OF data_r FOR VALUES FROM (0) TO (10)")
        check("CREATE TABLE data_bad PARTITION OF data_r FOR VALUES FROM (-3) TO (3)", "42P17")
        check("INSERT INTO data_r SELECT generate_series(-6,9)")
        check("SELECT n FROM data_r1 ORDER BY n")
        check("SELECT n FROM data_r2 ORDER BY n")
        check("INSERT INTO data_r VALUES (0),(10)", "23514")
        check("INSERT INTO data_r VALUES (NULL)", "23514")
        check("SELECT n FROM data_r ORDER BY n")
        check("SELECT n FROM ONLY data_r")
        check("BEGIN")
        check("INSERT INTO data_r VALUES (4),(-1)")
        check("ROLLBACK")
        check("SELECT count(*) FROM data_r")
        check("DROP TABLE data_r")
        check("SELECT n FROM data_r1", "42P01")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-cursors-') as temp:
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
        print(len(expected), 'range routing observations matched PostgreSQL')


if __name__ == '__main__':
    main()
