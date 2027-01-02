"""Compare point_include with PostgreSQL."""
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

        check("CREATE TABLE places (id int,p point,dist float8)")
        check("INSERT INTO places SELECT i,point(i,0), i::float8 FROM generate_series(1,120) i")
        check("INSERT INTO places VALUES (201,NULL,30),(202,'(0,0)',NULL)")
        check("CREATE INDEX point_idx ON places USING spgist(p) INCLUDE(dist)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        sql="SELECT p, dist FROM places ORDER BY p <-> '0,0' LIMIT 10"
        check(sql)
        check("EXPLAIN (COSTS OFF) "+sql)
        check("SELECT p,dist FROM places WHERE p IS NULL")
        check("UPDATE places SET dist=2.5 WHERE id=1")
        check(sql)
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
        print(len(expected), 'point_include observations matched PostgreSQL')


if __name__ == '__main__':
    main()
