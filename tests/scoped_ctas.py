"""Compare role-scoped CTAS with PostgreSQL."""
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
            check("CREATE USER role_writer")
            check("CREATE SCHEMA snapshots")
            check("CREATE TABLE snapshots.taken(a int)")
            check("CREATE TABLE snapshots.taken AS SELECT generate_series(1, 2)", "42P07")
            check("DROP TABLE snapshots.taken")
            check("GRANT ALL ON SCHEMA snapshots TO public")
            check("ALTER DEFAULT PRIVILEGES FOR ROLE role_writer REVOKE INSERT ON TABLES FROM role_writer")
            check("SET SESSION AUTHORIZATION role_writer")
            check("CREATE TABLE snapshots.items(a) AS SELECT generate_series(1,3)")
            check("INSERT INTO snapshots.items VALUES(4)","42501")
            check("PREPARE take AS SELECT generate_series(1,3)")
            check("CREATE TABLE snapshots.more(a) AS EXECUTE take WITH NO DATA")
            check("RESET SESSION AUTHORIZATION")
            check("DEALLOCATE take")
        check("SELECT * FROM snapshots.items ORDER BY a")
        check("SELECT * FROM snapshots.more")
        if restart:
            check("ALTER DEFAULT PRIVILEGES FOR ROLE role_writer GRANT INSERT ON TABLES TO role_writer")
            check("DROP SCHEMA snapshots CASCADE")
            check("DROP USER role_writer")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-scoped-ctas-') as temp:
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
        print(len(expected), 'scoped ctas observations matched PostgreSQL')


if __name__ == '__main__':
    main()
