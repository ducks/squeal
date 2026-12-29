"""Compare schema role options, catalog access and transaction rollback."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        check('CREATE ROLE conflict SUPERUSER NOSUPERUSER', '42601')
        check('CREATE ROLE schema_admin WITH SUPERUSER NOLOGIN')
        check('CREATE ROLE schema_reader NOSUPERUSER CREATEROLE')
        check('SET ROLE schema_admin')
        check('SHOW role')
        check("""SELECT rolname,rolsuper,rolcreaterole,rolcanlogin FROM pg_catalog.pg_authid
                 WHERE rolname IN ('schema_admin','schema_reader') ORDER BY rolname""")
        check('BEGIN')
        check('CREATE SCHEMA transient')
        check("SELECT nspname FROM pg_catalog.pg_namespace WHERE nspname='transient'")
        check('SET ROLE schema_reader')
        check('SHOW role')
        check('CREATE SCHEMA denied', '42501')
        check('ROLLBACK')
        check('SHOW role')
        check("SELECT nspname FROM pg_catalog.pg_namespace WHERE nspname='transient'")
        check("SELECT attname FROM pg_catalog.pg_attribute WHERE attrelid='pg_class'::regclass AND attname='oid'")
        check('RESET ROLE')
        check('SHOW role')
    return seen


def verify_restart(port):
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            return rows(events)

        check('SET ROLE schema_reader')
        check('SELECT rolname FROM pg_authid', '0A000')
        check('CREATE SCHEMA denied', '42501')
        check('SET ROLE schema_admin')
        assert check("SELECT rolsuper FROM pg_authid WHERE rolname='schema_admin'") == [['t']]
        check('RESET ROLE')
        check('DROP ROLE schema_admin')
        check('DROP ROLE schema_reader')


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-schema-roles-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            verify_restart(db.port)
        finally:
            db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'schema role observations matched PostgreSQL')


if __name__ == '__main__':
    main()
