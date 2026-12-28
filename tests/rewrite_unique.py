"""Compare key and payload rewrites with PostgreSQL."""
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
            check("CREATE TABLE sites (p int,id int, n smallint, UNIQUE(n) INCLUDE(p))")
            check("INSERT INTO sites VALUES (3,4,9)")
            check("CREATE UNIQUE INDEX backup_idx ON sites(id) INCLUDE(n)")
            check("ALTER TABLE sites ALTER COLUMN id TYPE bigint")
            check("ALTER TABLE sites ALTER COLUMN n TYPE int")
            check("ALTER TABLE sites DROP COLUMN p")
        check("SELECT * FROM sites")
        check("SELECT indexdef FROM pg_indexes WHERE tablename='sites'")
        check("SELECT conname FROM pg_constraint WHERE conrelid='sites'::regclass")
        check("INSERT INTO sites VALUES (4,10)", "23505")
        if restart:
            check("ALTER TABLE sites DROP COLUMN id")
            check("REINDEX INDEX backup_idx","42P01")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-rewrite-unique-') as temp:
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
        print(len(expected), 'rewrite unique observations matched PostgreSQL')


if __name__ == '__main__':
    main()
