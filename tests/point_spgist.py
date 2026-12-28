"""Compare SP-GiST point searches and maintenance with PostgreSQL."""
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
            check("CREATE TABLE sites (id int, p point)")
            for n in [9, 101]:
                check(f"CREATE INDEX invalid ON sites USING spgist(p) WITH (fillfactor={n})", "22023")
            check("CREATE INDEX lookup ON sites USING spgist(p) WITH (fillfactor=75)")
            check("INSERT INTO sites SELECT i,point(i,7) FROM generate_series(1,240) i")
            check("INSERT INTO sites VALUES (0,NULL),(5,point(5,7)),"
                  "(123,point(123 - 5e-7, 7 + 1e-6))")
            check("SELECT pg_get_indexdef('lookup'::regclass)")
            check("ALTER INDEX lookup SET (fillfactor=15)")
            check("REINDEX INDEX lookup")
        check("SET enable_seqscan=off")
        check("SELECT pg_get_indexdef('lookup'::regclass)")
        check("SELECT count(*) FROM sites WHERE p ~= '(5,7)'::point")
        check("SELECT count(*) FROM sites WHERE p <@ box(point(122.999999,7.0000004),"
              "point(122.9999999,7.0000016))")
        check("DELETE FROM sites WHERE id=5")
        check("VACUUM sites")
        check("SELECT count(*) FROM sites WHERE p ~= '(5,7)'::point")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-point-spgist-') as temp:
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
        print(len(expected), 'point SP-GiST observations matched PostgreSQL')


if __name__ == '__main__':
    main()
