"""Compare OID indexes and storage-free catalog rows on PostgreSQL and Squeal."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


CATALOGS = '(1213,1247,1255,3394,1260,1249,3501,2601,2602,2603,2616,2753,2604,2606,2607,3466,1259,2610,2611,2609,2615,3079,3456,3541)'
ATTRIBUTES = f"""SELECT c.oid, c.relname, a.attnum, a.atttypid, a.attnotnull
 FROM pg_class c JOIN pg_attribute a ON (a.attrelid=c.oid AND a.attname='oid')
 WHERE c.oid IN {CATALOGS} AND c.relkind='r' ORDER BY c.oid"""
KEYS = f"""SELECT i.indrelid, i.indexrelid, c.relname, c.relkind, i.indkey,
 i.indnatts, i.indnkeyatts, i.indimmediate, i.indisunique, i.indisprimary,
 i.indisvalid, i.indislive, i.indisready, pg_get_indexdef(i.indexrelid)
 FROM pg_index i JOIN pg_class c ON i.indexrelid=c.oid
 WHERE i.indrelid IN {CATALOGS} AND i.indisprimary AND i.indnatts=1
 AND c.relname::text LIKE '%_oid_index' ORDER BY i.indrelid"""
DEFAULTS = """SELECT oid,adnum FROM pg_attrdef
 WHERE adrelid='oid_test'::regclass ORDER BY adnum"""


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(col['oid'], col['length'], col['modifier'])
                      for e in events if e['tag'] == 'T' for col in e['columns']]
            records.append((sql, fields, rows(events)))
            return records[-1][2]

        attributes = check(ATTRIBUTES)
        keys = check(KEYS)
        assert len(attributes) == len(keys) == 18, (attributes, keys)
        assert [(r[0], r[2]) for r in attributes] == [(r[0], r[4]) for r in keys]
        check("SELECT 'pg_catalog.pg_class_oid_index'::regclass::oid")
        check("SELECT relname,relfilenode FROM pg_class WHERE oid IN (1213,1247,1249,1255,1259,1260,2662,2690) ORDER BY oid")
        check("CREATE TABLE oid_test (oid oid, a int DEFAULT 1, b int DEFAULT 2)")
        check("CREATE VIEW oid_test_view AS SELECT a FROM oid_test")
        check("SELECT relname,relfilenode FROM pg_class WHERE relname IN ('pg_stats','oid_test_view') ORDER BY relname")
        check("SELECT oid=relfilenode FROM pg_class WHERE relname='oid_test'")
        check("SELECT relname,relkind FROM pg_class WHERE relkind IN ('v','c','f','p','I') AND relfilenode<>0")
        check("SELECT indkey FROM pg_index WHERE indrelid='oid_test'::regclass")
        before = rows(query(client, DEFAULTS))
        assert len(before) == 2 and before[0][0] != before[1][0]
        check('BEGIN')
        check('ALTER TABLE oid_test ALTER COLUMN a SET DEFAULT 4')
        changed = rows(query(client, DEFAULTS))
        assert changed[0] != before[0] and changed[1] == before[1]
        check('ROLLBACK')
        assert rows(query(client, DEFAULTS)) == before
        check('ALTER TABLE oid_test ALTER COLUMN b SET DEFAULT 7')
        saved = rows(query(client, DEFAULTS))
        assert saved[1] != before[1] and saved[0] == before[0]
        check("SELECT adnum, pg_get_expr(adbin,adrelid) FROM pg_attrdef WHERE adrelid='oid_test'::regclass ORDER BY adnum")
        check(KEYS)
    return records, saved


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-oid-indexes-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected, _ = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual, saved = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        db = Server(base / 'native', base)
        try:
            with closing(NamedClient(db.port)) as c:
                assert rows(query(c, DEFAULTS)) == saved
                assert rows(query(c, KEYS)) == expected[-1][2]
                assert rows(query(c, "SELECT oid=relfilenode FROM pg_class WHERE relname='oid_test'")) == [['t']]
        finally:
            db.kill()
        print(len(expected), 'catalog observations covering 18 OID indexes, rollback and restart matched')


if __name__ == '__main__':
    main()
