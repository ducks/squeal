"""Compare spatial payloads with PostgreSQL."""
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
            check("CREATE TABLE sites (id int, p box, area box)")
            check("CREATE TABLE zones (id int, p box, area box)")
            check("CREATE INDEX bounds ON sites USING gist(p) INCLUDE (id,area)")
            check("CREATE INDEX extents ON zones USING spgist(p) INCLUDE (area,id)")
            check("CREATE INDEX legacy ON sites USING rtree(area) INCLUDE(id)")
            for method in ['brin','hash','gin']:
                check(f"CREATE INDEX fallback ON sites USING {method}(id) INCLUDE(p)", "0A000")
            for table in ['sites','zones']:
                check(f"INSERT INTO {table} VALUES(1,'1,1,2,2','4,5,6,7'),(2,'2,2,3,3',NULL)")
        check("SET enable_seqscan = off")
        check("SET enable_bitmapscan = off")
        for table in ['sites','zones']:
            check(f"SELECT * FROM {table} WHERE p && '(3,3),(0,0)'::box ORDER BY id")
            check(f"SELECT indexdef FROM pg_indexes WHERE tablename='{table}' ORDER BY indexname")
            check(f"UPDATE {table} SET area='(1,1),(4,4)' WHERE id=2")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-spatial-payloads-') as temp:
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
        print(len(expected), 'spatial payloads observations matched PostgreSQL')


if __name__ == '__main__':
    main()
