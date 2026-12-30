"""Compare catalog defaults and mutable SELECT privileges across restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


INITIAL = """SELECT objoid,classoid,objsubid,privtype,initprivs FROM pg_init_privs
    WHERE (classoid=1259 AND objoid IN (1255,1260,3394))
       OR (classoid=2615 AND objoid IN (11,2200)) ORDER BY objoid"""
CURRENT = """SELECT relname,relacl FROM pg_class
    WHERE relname IN ('pg_proc','pg_authid','priv_test') ORDER BY relname"""
COLUMNS = """SELECT attrelid,attname,attnum,attacl FROM pg_attribute
    WHERE attrelid IN (1255,1260) AND attname IN ('prosrc','rolname','rolsuper',
        'pronargdefaults','proargdefaults','proallargtypes','proargmodes','proargnames','probin','prosqlbody')
    ORDER BY attrelid,attnum"""
LOCAL = """SELECT attname,attacl FROM pg_attribute
    WHERE attrelid='priv_test'::regclass AND attnum>0 ORDER BY attnum"""


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            types = [(c['oid'], c['length'], c['modifier']) for e in result if e['tag'] == 'T'
                     for c in e['columns']]
            tags = [e['command'] for e in result if e['tag'] == 'C']
            records.append((sql, rows(result), types, tags, errors))

        check('SELECT oid,rolname,rolsuper FROM pg_authid WHERE oid=10')
        check(INITIAL)
        check(CURRENT)
        check(COLUMNS)
        if not restart:
            check("CREATE TABLE acl_snapshot AS SELECT relname, relacl FROM pg_class WHERE relname IN ('pg_authid','pg_proc')")
        check('SELECT * FROM acl_snapshot ORDER BY relname')
        if restart:
            check(LOCAL)
            check('DROP TABLE priv_test')
            check('CREATE TABLE priv_test (a int, b text)')
            check(LOCAL)
            check(CURRENT)
            return records
        check('GRANT SELECT ON pg_proc TO CURRENT_USER')
        check('GRANT SELECT (prosrc) ON pg_proc TO CURRENT_USER')
        check('GRANT SELECT (pronargdefaults,proargdefaults,proallargtypes,proargmodes,'
              'proargnames,probin,prosqlbody) ON pg_proc TO CURRENT_USER')
        check('GRANT SELECT (rolname, rolsuper) ON pg_authid TO CURRENT_USER')
        check('GRANT SELECT (prosrc) ON pg_catalog.pg_proc TO CURRENT_USER')
        check(INITIAL)
        check(COLUMNS)
        check('BEGIN')
        check('REVOKE SELECT ON pg_proc FROM CURRENT_USER')
        check('REVOKE SELECT (rolname) ON pg_authid FROM CURRENT_USER')
        check(CURRENT)
        check(COLUMNS)
        check(INITIAL)
        check('ROLLBACK')
        check(COLUMNS)
        check('GRANT SELECT ON absent TO CURRENT_USER', '42P01')
        check('CREATE TABLE priv_test (a int, b text)')
        check('GRANT SELECT (b, missing) ON priv_test TO CURRENT_USER', '42703')
        check(LOCAL)
        check('GRANT SELECT (a) ON priv_test TO CURRENT_USER')
        check(CURRENT)
        check(LOCAL)
        check('GRANT SELECT ON TABLE priv_test TO CURRENT_USER')
        check(CURRENT)
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-privs-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
                with closing(NamedClient(db.port)) as client:
                    if not restart:
                        check_sql = "CREATE TABLE as_select1 AS SELECT * FROM pg_class WHERE relkind = 'r'"
                        assert error_code(query(client, check_sql)) is None
                    assert rows(query(client, "SELECT relname FROM as_select1 WHERE relname = 'pg_proc'")) == [['pg_proc']]
                    assert error_code(query(client, 'GRANT SELECT ON pg_proc TO PUBLIC')) == '0A000'
            finally:
                db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'privilege observations including restart matched PostgreSQL')


if __name__ == '__main__':
    main()
