"""Compare GiST covering box scans and index definitions with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("CREATE TABLE sites (id int, p box, level bigint)")
            check("INSERT INTO sites SELECT i,box(point(i,i),point(i+1,i+1)),i*3 FROM generate_series(1,120) i")
            check("CREATE INDEX bounds ON sites USING gist(p) INCLUDE (level,id)")
            check("INSERT INTO sites VALUES (201,NULL,3),(202,box(point(4,4)),NULL)")
            check("UPDATE sites SET level=999 WHERE id=3")
            check("DELETE FROM sites WHERE id=5")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SELECT pg_get_indexdef('bounds'::regclass)")
        check("SELECT indnkeyatts,indnatts,indkey FROM pg_index WHERE indexrelid='bounds'::regclass")
        check("EXPLAIN (costs off) SELECT * FROM sites WHERE p <@ box(point(1,1),point(10,10))")
        check("SELECT * FROM sites WHERE p <@ box(point(1,1),point(10,10)) ORDER BY id")
        check("SELECT * FROM sites WHERE p && '(4,4),(4,4)'::box ORDER BY id")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-gist-include-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'covering GiST observations matched PostgreSQL')


if __name__ == '__main__':
    main()
