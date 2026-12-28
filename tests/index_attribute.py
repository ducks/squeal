"""Compare index attribute catalogs with PostgreSQL."""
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
            check("CREATE INDEX bounds ON sites USING gist(p) INCLUDE (id)")
            check("CREATE INDEX levels ON sites(level,id) INCLUDE (id,p)")
            check("CREATE UNIQUE INDEX backup_idx ON sites(id) INCLUDE(level)")
            check("CREATE INDEX positive ON sites(id) WHERE id > 0")
        for index in ['bounds','levels','backup_idx','positive','pg_attribute_relid_attnum_index']:
            check("SELECT indclass,indkey,indpred IS NULL FROM pg_index "
                  f"WHERE indexrelid='{index}'::regclass")
        for index in ['bounds','levels','backup_idx','positive']:
            check("SELECT attnum,attname,atttypid FROM pg_attribute "
                  f"WHERE attrelid='{index}'::regclass AND attnum>0 ORDER BY attnum")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-index-attribute-') as temp:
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
        print(len(expected), 'index attribute observations matched PostgreSQL')


if __name__ == '__main__':
    main()
