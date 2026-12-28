"""Compare SP-GiST rescans and large UNION ALL writes with PostgreSQL."""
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
            check("CREATE TABLE dictionary (id int, item text)")
            check("INSERT INTO dictionary(id,item) SELECT g,'x'||g FROM generate_series(1,10000) g "
                  "UNION ALL SELECT g,'y'||g FROM generate_series(1,203) g")
            check("CREATE TABLE shapes (b box)")
            check("INSERT INTO shapes SELECT box(point(i,i),point(i+1,i+1)) "
                  "FROM generate_series(1,70) i")
            check("CREATE INDEX shape_index ON shapes USING spgist(b)")
        check("SELECT count(*) FROM dictionary")
        check("SELECT count(*) FROM dictionary WHERE id=203 AND item='y203'")
        for op in ['EXISTS', 'NOT EXISTS']:
            check("SELECT count(*) FROM (VALUES (point(4,4)),(point(100,100)),"
                  "(point(5,5)),(point(NULL,2)),(point(3,7))) outer_v(p) WHERE "
                  + op + " (SELECT * FROM shapes s WHERE s.b && box(outer_v.p,outer_v.p))")
        check("SELECT count(*) FROM (VALUES (10),(1),(3)) v(id) WHERE EXISTS "
              "(SELECT * FROM dictionary d WHERE d.id < v.id)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-spatial-rescan-') as temp:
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
        print(len(expected), 'rescan observations matched PostgreSQL')


if __name__ == '__main__':
    main()
