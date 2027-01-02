"""Compare kd_points with PostgreSQL."""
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
        check("INSERT INTO places SELECT point(i, 100-i) FROM generate_series(1,100) i")
        check("INSERT INTO places VALUES (NULL), ('(2,98)')")
        check("CREATE INDEX kd_places ON places USING spgist(p kd_point_ops)")
        check("SELECT pg_get_indexdef('kd_places'::regclass)")
        check("SELECT indclass FROM pg_index WHERE indexrelid='kd_places'::regclass")
        check("SET enable_seqscan=off")
        check("SELECT count(*) FROM places WHERE p <@ box '(1,99,40,60)'")
        check("CREATE TABLE numbers(n integer)")
        check("CREATE INDEX wrong ON numbers USING spgist(n kd_point_ops)", "42804")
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
        print(len(expected), 'kd_points observations matched PostgreSQL')


if __name__ == '__main__':
    main()
