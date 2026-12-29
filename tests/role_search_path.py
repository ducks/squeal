"""Compare search path defaults through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        config = "SELECT rolconfig FROM pg_roles WHERE rolname='configured'"
        if not restarted:
            check("CREATE ROLE configured")
            check(config)
            check("ALTER ROLE configured SET search_path = tenant_data")
            check(config)
            check("SET ROLE configured")
            check("SHOW search_path")
            check("ALTER ROLE configured SET search_path TO tenant_other")
            check("RESET ROLE")
            check(config)
            check("BEGIN")
            check("ALTER ROLE configured RESET search_path")
            check(config)
            check("ROLLBACK")
        check(config)
        if restarted:
            check("ALTER ROLE configured SET search_path = DEFAULT")
            check(config)
            check("DROP ROLE configured")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-role-settings-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'role setting observations matched PostgreSQL')


if __name__ == '__main__':
    main()
