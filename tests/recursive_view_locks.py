"""Compare recursive and invoker view locks through restart."""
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
            denial = next((e['fields']['M'] for e in events if e['tag'] == 'E' and code == "42501"), None)
            seen.append((sql, fields, rows(events), code, denial))

        locks = ("SELECT relname FROM pg_locks l, pg_class c WHERE l.relation=c.oid "
                 "AND mode='AccessExclusiveLock' AND relname LIKE 'locking_%' ORDER BY relname")
        if not restarted:
            check("CREATE ROLE locking_actor")
            check("CREATE SCHEMA lock_checks")
            check("GRANT USAGE ON SCHEMA lock_checks TO locking_actor")
            check("CREATE TABLE lock_checks.locking_t(a int)")
            check("CREATE TABLE locking_t(a int)")
            check("CREATE VIEW locking_v1 AS SELECT * FROM locking_t")
            check("CREATE VIEW locking_v2 AS SELECT * FROM locking_v1")
            check("CREATE OR REPLACE VIEW locking_v1 AS SELECT * FROM locking_v2")
            check("CREATE VIEW locking_v3 AS SELECT * FROM locking_v2")
            check("CREATE VIEW locking_def AS SELECT * FROM locking_t")
            check("CREATE VIEW locking_inv WITH (security_invoker) AS SELECT * FROM locking_t")
            check("GRANT UPDATE ON TABLE locking_inv TO locking_actor")
            check("GRANT UPDATE ON TABLE locking_def TO locking_actor")
        check("SET search_path = lock_checks")
        check("BEGIN")
        check("LOCK TABLE locking_t")
        check(locks)
        check("ROLLBACK")
        check("RESET search_path")
        check("SELECT * FROM locking_v2", "42P17")
        check("BEGIN")
        check("LOCK TABLE locking_v3")
        check(locks)
        check("ROLLBACK")
        check("SET ROLE locking_actor")
        check("BEGIN")
        check("LOCK TABLE lock_checks.locking_t", "42501")
        check("ROLLBACK")
        check("BEGIN")
        check("LOCK TABLE locking_inv", "42501")
        check("ROLLBACK")
        check("BEGIN")
        check("LOCK TABLE locking_def")
        check(locks)
        check("ROLLBACK")
        check("RESET ROLE")
        if restarted:
            check("GRANT UPDATE ON TABLE locking_t TO locking_actor")
            check("SET ROLE locking_actor")
            check("BEGIN")
            check("LOCK TABLE locking_inv")
            check(locks)
            check("ROLLBACK")
            check("RESET ROLE")
            check("DROP VIEW locking_v2", "2BP01")
            check("DROP VIEW locking_v2 CASCADE")
            check("SELECT * FROM locking_v1", "42P01")
            check("SELECT * FROM locking_v3", "42P01")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-recursive-views-') as tmp:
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
        print(len(expected), 'recursive view observations matched PostgreSQL')


if __name__ == '__main__':
    main()
