"""Compare independent role attributes, role views and transaction rollback."""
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

        attrs = ("rolname,rolsuper,rolinherit,rolcreaterole,rolcreatedb,rolcanlogin,"
                 "rolreplication,rolbypassrls,rolconnlimit,rolpassword,rolvaliduntil")

        def inspect():
            for catalog in ['pg_authid','pg_roles']:
                check(f"SELECT {attrs} FROM {catalog} WHERE rolname IN ('viewer','manager') ORDER BY rolname")

        if not restarted:
            check("CREATE ROLE viewer")
            check("CREATE USER manager WITH SUPERUSER NOINHERIT")
            inspect()
            check("ALTER USER manager NOSUPERUSER CREATEDB CREATEROLE BYPASSRLS REPLICATION")
            check("ALTER ROLE viewer WITH LOGIN NOCREATEDB NOREPLICATION INHERIT")
            inspect()
            check("BEGIN")
            check("ALTER USER manager INHERIT NOBYPASSRLS NOLOGIN")
            inspect()
            check("ROLLBACK")
            check("ALTER ROLE absent NOINHERIT", "42704")
            check("ALTER ROLE viewer CREATEDB NOCREATEDB", "42601")
        inspect()
        if restarted:
            check("ALTER ROLE viewer NOLOGIN")
            check("DROP ROLE viewer")
            check("DROP USER manager")
            inspect()
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-role-attributes-') as tmp:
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
        print(len(expected), 'role attribute observations matched PostgreSQL')


if __name__ == '__main__':
    main()
