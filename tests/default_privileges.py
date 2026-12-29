"""Compare default privileges through restart."""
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

        statement = "ALTER DEFAULT PRIVILEGES FOR ROLE maker IN SCHEMA samples "
        acl = ("SELECT relname,relacl FROM pg_class WHERE relname IN "
               "('sample_early','sample_public','sample_new','sample_late') ORDER BY 1")
        if not restarted:
            check("CREATE ROLE maker")
            check("CREATE ROLE reader")
            check("GRANT CREATE ON DATABASE postgres TO maker")
            check("GRANT CREATE ON SCHEMA public TO PUBLIC")
            check("SET ROLE maker")
            check("CREATE SCHEMA samples")
            check("CREATE TABLE samples.sample_early(i int)")
            check(statement + "GRANT ALL ON TABLES TO reader")
            check("CREATE TABLE sample_public(i int)")
            check("RESET ROLE")
            check(acl)
        else:
            check("SET ROLE maker")
            check("CREATE TABLE samples.sample_new(i int)")
            check("BEGIN")
            check(statement + "REVOKE ALL ON TABLES FROM reader")
            check("ROLLBACK")
            check(statement + "REVOKE ALL ON TABLES FROM reader")
            check("CREATE TABLE samples.sample_late(i int)")
            check("RESET ROLE")
            check(acl)
            check(statement + "GRANT ALL ON TABLES TO reader")
            check("CREATE ROLE successor")
            check("REASSIGN OWNED BY maker TO successor")
            check("DROP OWNED BY reader")
            check(acl)
            check("DROP ROLE reader")
            check("DROP OWNED BY maker")
            check("DROP ROLE maker")
            check("DROP OWNED BY successor")
            check("DROP ROLE successor")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-default-grants-') as tmp:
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
        print(len(expected), 'default privilege observations matched PostgreSQL')


if __name__ == '__main__':
    main()
