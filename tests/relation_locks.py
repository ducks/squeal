"""Compare explicit relation locks through restart."""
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

        locks = ("SELECT relname,mode,granted FROM pg_locks l, pg_class c WHERE l.relation=c.oid "
                 "AND relname LIKE 'locking_%' ORDER BY relname,mode")
        if not restarted:
            check("CREATE ROLE locking_actor")
            check("CREATE TABLE locking_base(a int)")
            check("CREATE TABLE locking_child(b int) INHERITS (locking_base)")
            check("CREATE VIEW locking_v AS SELECT * FROM locking_base")
            check("CREATE VIEW locking_nested AS SELECT * FROM locking_v")
            check("GRANT UPDATE ON TABLE locking_v TO locking_actor")
        check("SET ROLE locking_actor")
        check("BEGIN")
        check("LOCK TABLE locking_base", "42501")
        check("ROLLBACK")
        check("BEGIN")
        check("LOCK TABLE locking_v")
        check(locks)
        check("ROLLBACK")
        check("RESET ROLE")
        check("LOCK TABLE locking_base", "25P01")
        check("BEGIN")
        check("LOCK TABLE ONLY locking_base IN ACCESS SHARE MODE")
        check("SAVEPOINT before_nested")
        check("LOCK TABLE locking_nested IN EXCLUSIVE MODE NOWAIT")
        check(locks)
        check("ROLLBACK TO before_nested")
        check(locks)
        check("LOCK TABLE locking_base *")
        check(locks)
        check("COMMIT")
        check(locks)
        check("BEGIN")
        for mode in ("ACCESS SHARE", "ROW SHARE", "ROW EXCLUSIVE", "SHARE UPDATE EXCLUSIVE",
                     "SHARE", "SHARE ROW EXCLUSIVE", "EXCLUSIVE", "ACCESS EXCLUSIVE"):
            check(f"LOCK locking_base IN {mode} MODE NOWAIT")
            check(f"LOCK TABLE locking_base IN {mode} MODE")
        check(locks)
        check("ROLLBACK")
        check(locks)
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-relation-locks-') as tmp:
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
        print(len(expected), 'lock observations matched PostgreSQL')


if __name__ == '__main__':
    main()
