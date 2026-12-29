"""Compare extension and server views with PostgreSQL."""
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

        for view in ('pg_available_extensions', 'pg_available_extension_versions',
                     'pg_config', 'pg_hba_file_rules', 'pg_file_settings', 'pg_ident_file_mappings',
                     'pg_prepared_xacts', 'pg_stat_wal_receiver'):
            check(f"SELECT * FROM pg_catalog.{view} LIMIT 0")
            check(f"SELECT oid,relkind FROM pg_class WHERE relname='{view}'")
        check("SELECT count(*) > 20 FROM pg_config")
        check("SELECT count(*) FROM pg_config WHERE name='VERSION'")
        check("SELECT count(*) FROM pg_available_extensions WHERE installed_version IS NULL AND name='missing'")
        check("SELECT count(*)>0 FROM pg_hba_file_rules WHERE error IS NULL")
        check("SELECT count(*) FROM pg_prepared_xacts")
        check("SELECT count(*) FROM pg_stat_wal_receiver")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-server-views-') as temp:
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
        print(len(expected), 'server views observations matched PostgreSQL')


if __name__ == '__main__':
    main()
