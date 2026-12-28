"""Compare owner privileges through restart."""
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

        table = "SELECT relname,relowner::regrole FROM pg_class WHERE relname='tenant_table'"
        schema = "SELECT nspowner::regrole FROM pg_namespace WHERE nspname='tenant_data'"
        if not restarted:
            check("CREATE ROLE manager CREATEROLE")
            check("GRANT CREATE ON SCHEMA public TO PUBLIC")
            check("GRANT CREATE ON DATABASE postgres TO manager WITH GRANT OPTION")
            check("SET SESSION AUTHORIZATION manager")
            check("SET createrole_self_grant = 'set, inherit'")
            check("CREATE ROLE tenant")
            check("GRANT CREATE ON DATABASE postgres TO tenant")
            check("SET SESSION AUTHORIZATION tenant")
            check("CREATE TABLE tenant_table(i int)")
            check("ALTER TABLE tenant_table ADD COLUMN note text")
            check("CREATE INDEX tenant_idx ON tenant_table(i)")
            check("CREATE VIEW tenant_view AS SELECT * FROM pg_catalog.pg_class")
            check("REVOKE ALL PRIVILEGES ON tenant_table FROM PUBLIC")
            check("SET SESSION AUTHORIZATION manager")
            check("CREATE SCHEMA tenant_data AUTHORIZATION tenant")
            check(schema)
            check("ALTER SCHEMA tenant_data OWNER TO manager")
            check(schema)
            check("ALTER TABLE tenant_table OWNER TO manager")
            check(table)
            check("ALTER TABLE tenant_table OWNER TO tenant")
            check("REVOKE INHERIT OPTION FOR tenant FROM manager")
            check("ALTER SCHEMA tenant_data OWNER TO tenant")
            check("ALTER TABLE tenant_table OWNER TO manager", "42501")
            check("RESET SESSION AUTHORIZATION")
        check(table)
        check(schema)
        check("SELECT relname FROM tenant_view WHERE relname='tenant_table'")
        if restarted:
            check("SET SESSION AUTHORIZATION manager")
            check("GRANT tenant TO manager WITH INHERIT TRUE, SET FALSE")
            check("ALTER TABLE tenant_table OWNER TO manager")
            check("ALTER TABLE tenant_table OWNER TO tenant","42501")
            check("REASSIGN OWNED BY manager TO tenant","42501")
            check("RESET SESSION AUTHORIZATION")
            check("BEGIN")
            check("REASSIGN OWNED BY manager TO tenant")
            check(table)
            check("ROLLBACK")
            check(table)
            check("DROP VIEW tenant_view")
            check("DROP TABLE tenant_table")
            check("DROP SCHEMA tenant_data")
            check("REVOKE CREATE ON DATABASE postgres FROM manager CASCADE")
            check("DROP ROLE tenant")
            check("DROP ROLE manager")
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
        print(len(expected), 'ownership observations matched PostgreSQL')


if __name__ == '__main__':
    main()
