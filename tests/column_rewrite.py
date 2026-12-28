"""Compare column rewrites and dependent GiST indexes with PostgreSQL."""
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
            check("CREATE TABLE sites (id int, p box, level smallint)")
            check("INSERT INTO sites VALUES (1,box(point(2,3)),5),(3,NULL,NULL)")
            check("CREATE INDEX bounds ON sites USING gist(p) INCLUDE (id)")
            check("CREATE INDEX levels ON sites USING gist(p) INCLUDE (level)")
            check("ALTER TABLE sites ALTER id TYPE bigint")
            check("ALTER TABLE sites ALTER COLUMN level TYPE int")
            check("SELECT * FROM sites ORDER BY id")
            check("ALTER TABLE sites DROP COLUMN id")
        check("SELECT * FROM sites ORDER BY level")
        check("SELECT indexdef FROM pg_indexes WHERE tablename='sites' ORDER BY indexname")
        check("SELECT * FROM sites WHERE p && '(4,4),(1,1)'::box")
        if restart:
            check("ALTER TABLE sites DROP COLUMN p")
            check("SELECT count(*) FROM pg_indexes WHERE tablename='sites'")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-column-rewrite-') as temp:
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
        print(len(expected), 'column rewrite observations matched PostgreSQL')


if __name__ == '__main__':
    main()
