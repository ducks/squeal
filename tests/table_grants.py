"""Compare table grant chains through restart."""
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

        acl = "SELECT relacl FROM pg_class WHERE relname='docs'"
        if not restarted:
            check("CREATE ROLE writer")
            check("CREATE ROLE reader")
            check("CREATE GROUP observers")
            check("CREATE TABLE docs(i int)")
            check("GRANT SELECT ON TABLE docs TO GROUP observers")
            check("GRANT ALL ON TABLE docs TO reader, writer")
            check(acl)
            check("DROP ROLE reader", "2BP01")
            check("REVOKE SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,MAINTAIN ON docs FROM reader")
            check(acl)
            check("DROP ROLE reader", "2BP01")
            check("REVOKE TRIGGER ON docs FROM reader")
            check("REVOKE ALL ON docs FROM writer")
            check("GRANT ALL ON TABLE docs TO writer WITH GRANT OPTION")
            check("SET ROLE writer")
            check("GRANT ALL ON TABLE docs TO reader")
            check("RESET ROLE")
        check(acl)
        check("SET ROLE observers")
        check("BEGIN")
        check("LOCK TABLE docs IN ACCESS SHARE MODE")
        check("ROLLBACK")
        check("BEGIN")
        check("LOCK TABLE docs", "42501")
        check("ROLLBACK")
        check("RESET ROLE")
        if restarted:
            check("REVOKE ALL ON TABLE docs FROM writer", "2BP01")
            check("SET ROLE writer")
            check("REVOKE ALL ON TABLE docs FROM reader")
            check("RESET ROLE")
            check("REVOKE ALL ON docs FROM writer")
            check("REVOKE SELECT ON docs FROM GROUP observers")
            check(acl)
            check("DROP GROUP observers")
            check("DROP ROLE reader")
            check("DROP ROLE writer")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-table-grants-') as tmp:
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
        print(len(expected), 'table grant observations matched PostgreSQL')


if __name__ == '__main__':
    main()
