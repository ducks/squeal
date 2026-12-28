"""Compare DROP OWNED through restart."""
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
        owners = ("SELECT relname,relowner::regrole FROM pg_class WHERE "
                  "relname IN ('docs','tasks','tasks_id_seq','tasks_pkey','manual') ORDER BY 1")
        if not restarted:
            check("CREATE ROLE writer")
            check("CREATE ROLE reader")
            check("CREATE ROLE recipient")
            check("GRANT CREATE ON SCHEMA public TO PUBLIC")
            check("GRANT CREATE ON DATABASE postgres TO writer")
            check("CREATE TABLE docs(i int)")
            check("GRANT ALL ON docs TO writer WITH GRANT OPTION")
            check("SET ROLE writer")
            check("CREATE SCHEMA archive")
            check("CREATE TABLE tasks(id serial primary key)")
            check("CREATE SEQUENCE manual")
            check("GRANT ALL ON docs TO reader")
            check("DROP OWNED BY writer,reader", "42501")
            check("RESET ROLE")
            check(owners)
            check("ALTER TABLE tasks OWNER TO recipient")
            check(owners)
            check("BEGIN")
            check("DROP OWNED BY writer")
            check(acl)
            check(owners)
            check("ROLLBACK")
        check(acl)
        check(owners)
        if restarted:
            check("DROP OWNED BY writer")
            check(acl)
            check(owners)
            check("DROP ROLE writer")
            check("DROP OWNED BY recipient,reader")
            check(owners)
            check("DROP ROLE recipient")
            check("DROP ROLE reader")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-drop-owned-') as tmp:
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
        print(len(expected), 'DROP OWNED observations matched PostgreSQL')


if __name__ == '__main__':
    main()
