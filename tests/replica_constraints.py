"""Compare replica constraints through restart."""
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

        constraints = ("SELECT conname,condeferrable,condeferred FROM pg_constraint "
                       "WHERE conname IN ('codes_u','pkeys_pk') ORDER BY 1")
        if not restarted:
            check("CREATE TABLE codes(i int NOT NULL, CONSTRAINT codes_u UNIQUE (i) DEFERRABLE)")
            check("CREATE TABLE pkeys(i int CONSTRAINT pkeys_pk PRIMARY KEY DEFERRABLE)")
            check("INSERT INTO codes VALUES(1),(2)")
            check("INSERT INTO pkeys VALUES(1),(2)")
            check("CREATE TABLE documents(k int, v text)")
            check("CREATE UNIQUE INDEX docs_const ON documents(k,(47))")
            check("INSERT INTO documents VALUES(1,NULL)")
            check("INSERT INTO documents VALUES(1,'different')","23505")
            check("CREATE TABLE parts(id int NOT NULL) PARTITION BY LIST(id)")
            check("CREATE TABLE leaf(id int NOT NULL)")
            check("INSERT INTO leaf VALUES(1)")
            check("ALTER TABLE ONLY parts ATTACH PARTITION leaf FOR VALUES IN (2)","23514")
            check("ALTER TABLE ONLY parts ATTACH PARTITION leaf FOR VALUES IN (1)")
            check(constraints)
        else:
            check(constraints)
            for table, key in (("codes", "codes_u"), ("pkeys","pkeys_pk")):
                check("ALTER TABLE " + table + " REPLICA IDENTITY USING INDEX " + key,"0A000")
                check("UPDATE " + table + " SET i = i+1")
                check("SELECT i FROM " + table + " ORDER BY 1")
                check("UPDATE " + table + " SET i = 1","23505")
            check("INSERT INTO documents VALUES(1,'different')","23505")
            check("SELECT id FROM parts")
            check("SELECT pg_get_partkeydef('parts'::regclass)")
            check("SELECT pg_get_expr(relpartbound,oid) FROM pg_class WHERE relname='leaf'")
            check("SELECT array(SELECT 'p.' || x FROM pg_catalog.unnest(ARRAY['ab','x',NULL]) AS x)")
            check("SELECT array(SELECT 'prefix:' || x FROM unnest(NULL::text[]) x)")
            check("CREATE UNIQUE INDEX docs_part ON documents(k) WHERE v != 'abc'")
            check("SELECT pg_get_indexdef('docs_part'::regclass,0,true)")
            check("ALTER TABLE documents REPLICA IDENTITY USING INDEX docs_const","0A000")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-replica-constraints-') as tmp:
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
        print(len(expected), 'replica constraints observations matched PostgreSQL')


if __name__ == '__main__':
    main()
