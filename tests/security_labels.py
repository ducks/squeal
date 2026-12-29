"""PostgreSQL security label provider precedence and administrative DDL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDH')
                      for e in events if e['tag'] in 'EN']
            records.append((sql, fields, rows(events), errors))

        def ids():
            result = []
            for sql in ("SELECT oid FROM pg_authid WHERE rolname = 'label_person'",
                        "SELECT oid FROM pg_type WHERE typname = 'label_text'"):
                values = rows(query(client, sql))
                assert len(values) == 1 and int(values[0][0]) >= 16384
                result.append(values[0][0])
            return result

        def read():
            check("SELECT rolname,rolsuper,rolcreaterole,rolcanlogin FROM pg_authid WHERE rolname IN ('label_person','label_group') ORDER BY 1")
            check("SELECT c.relname,a.rolname FROM pg_class c JOIN pg_authid a ON c.relowner=a.oid WHERE c.relname='objects'")
            check("SELECT typname, typtype, typbasetype, typinput, typcollation, typelem::regtype FROM pg_type WHERE typname IN ('label_text','_label_text') ORDER BY 1")
            check("SELECT 'label_text'::regtype, 'public.label_text[]'::regtype")
            check("SELECT x::text FROM objects")
            check("SELECT 'ok'::label_text::text")
            check("SELECT ('{first,last}'::label_text[])[2]::text")
            check("SECURITY LABEL ON TABLE objects IS NULL", '22023')
            check("SECURITY LABEL FOR 'widget' ON ROLE label_person IS 'active'", '22023')
            check("SECURITY LABEL FOR Missing ON TABLE public.no_object IS 'x'", '22023')
            check("SECURITY LABEL ON ROLE no_such_role IS NULL", '22023')
            check("DROP USER label_person", '2BP01')
            check("DROP DOMAIN label_text", '2BP01')

        if not restart:
            check("DROP ROLE IF EXISTS label_person")
            check("CREATE USER label_person WITH CREATEROLE")
            check("CREATE ROLE label_group")
            check("CREATE USER label_person", '42710')
            check("CREATE DOMAIN label_text AS text")
            check("CREATE DOMAIN label_text AS text", '42710')
            check("CREATE TABLE objects (x label_text)")
            check("INSERT INTO objects VALUES ('stored')")
            check("SET ROLE missing_person", '22023')
            check("ALTER TABLE objects OWNER TO missing_person", '42704')
            check("ALTER TABLE objects OWNER TO label_person")
            check("BEGIN")
            check("ALTER TABLE objects OWNER TO label_group")
            check("DROP USER label_person")
            check("ROLLBACK")
        identities = ids()
        read()
        if not restart:
            check("BEGIN")
        check("DROP TABLE objects")
        check("DROP ROLE label_group")
        check("DROP USER label_person")
        check("DROP DOMAIN label_text")
        check("SELECT rolname FROM pg_authid WHERE rolname IN ('label_person','label_group')")
        check("SELECT typname FROM pg_type WHERE typname IN ('label_text','_label_text')")
        check("DROP USER label_person", "42704")
        if not restart:
            check("ROLLBACK")
            assert ids() == identities
        return records, identities


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-labels-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected, _ = observe(pg.port)
            after, _ = observe(pg.port, True)
        finally:
            pg.kill()
        for restart, want in [(False, expected), (True, after)]:
            db = Server(base / 'native', base)
            try:
                actual, ids = observe(db.port, restart)
                if restart:
                    assert ids == saved
                else:
                    saved = ids
                for a, b in zip(want, actual, strict=True):
                    assert a == b, (a, b)
            finally:
                db.kill()
        print(len(expected) + len(after), 'security label and DDL checks including restart matched')


if __name__ == '__main__':
    main()
