"""Compare point_rescan with PostgreSQL."""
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
        check("INSERT INTO places SELECT point(i,0) FROM generate_series(1,10000) i")
        check("INSERT INTO places VALUES (NULL), ('(0,0)'), ('(1,0)')")
        check("CREATE INDEX kd_places ON places USING spgist(p kd_point_ops)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SELECT (SELECT p FROM places ORDER BY p <-> pt, p <-> '0,0' LIMIT 1) "
              "FROM (VALUES(point '2,0'),(NULL),('123.5,0')) pts(pt)")
        check("SELECT (SELECT p FROM places ORDER BY p <-> pt, p <-> '500,0' LIMIT 1) "
              "FROM (VALUES(point '2.5,0'),(NULL),('123.5,0')) pts(pt)")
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
        print(len(expected), 'point_rescan observations matched PostgreSQL')


if __name__ == '__main__':
    main()
