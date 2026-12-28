"""Compare role administration, comments and grants through restart."""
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

        comment = "SELECT shobj_description('tenant'::regrole,'pg_authid') AS description"
        if not restarted:
            check("CREATE ROLE manager CREATEROLE")
            check("CREATE ROLE unrelated")
            check("GRANT CREATE ON DATABASE postgres TO manager WITH GRANT OPTION")
            check("SET SESSION AUTHORIZATION manager")
            check("CREATE ROLE bad SUPERUSER", "42501")
            check("CREATE ROLE bad CREATEDB", "42501")
            check("CREATE ROLE bad BYPASSRLS", "42501")
            check("CREATE ROLE bad REPLICATION", "42501")
            check("ALTER ROLE unrelated LOGIN", "42501")
            check("COMMENT ON ROLE unrelated IS 'denied'", "42501")
            check("CREATE ROLE delegate CREATEROLE")
            check("SET SESSION AUTHORIZATION delegate")
            check("CREATE ROLE indirect")
            check("SET SESSION AUTHORIZATION manager")
            check("DROP ROLE indirect")
            check("DROP ROLE delegate")
            check("CREATE ROLE tenant CONNECTION LIMIT 7")
            check("COMMENT ON ROLE tenant IS 'provisioned'")
            check(comment)
            check("ALTER ROLE tenant SUPERUSER", "42501")
            check("ALTER ROLE tenant RENAME TO tenant_one")
            check("ALTER ROLE tenant_one RENAME TO tenant")
            check("ALTER ROLE tenant CONNECTION LIMIT 5 LOGIN")
            check("SET ROLE tenant", "42501")
            check("BEGIN")
            check("COMMENT ON ROLE tenant IS NULL")
            check(comment)
            check("ROLLBACK")
            check("GRANT CREATE ON DATABASE postgres TO tenant")
            check("SET createrole_self_grant = 'set, inherit'")
            check("CREATE ROLE account")
            check("SET ROLE account")
            check("RESET ROLE")
            check("RESET SESSION AUTHORIZATION")
        check(comment)
        check("SELECT rolname,rolconnlimit,rolcanlogin FROM pg_roles WHERE rolname='tenant'")
        if restarted:
            check("SET SESSION AUTHORIZATION manager")
            check("SET ROLE account")
            check("RESET ROLE")
            check("REVOKE INHERIT OPTION FOR account FROM manager")
            check("GRANT account TO manager WITH INHERIT TRUE, SET FALSE")
            check("SET ROLE account", "42501")
            check("DROP ROLE account")
            check("DROP ROLE tenant", "2BP01")
            check("RESET SESSION AUTHORIZATION")
            check("REVOKE CREATE ON DATABASE postgres FROM manager CASCADE")
            check("DROP ROLE tenant, tenant")
            check("DROP ROLE manager")
            check("DROP ROLE unrelated")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-role-membership-') as tmp:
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
        print(len(expected), 'role membership observations matched PostgreSQL')


if __name__ == '__main__':
    main()
