"""Probe publication catalog against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        check("CREATE TABLE pub_probe (a int, b text, c int)")
        check("CREATE TABLE pub_child () INHERITS (pub_probe)")
        check("CREATE TEMP TABLE local_probe (v int)")
        check("SELECT pg_relation_is_publishable('local_probe')")
        check("CREATE INDEX pub_idx ON pub_probe (a)")
        check("CREATE VIEW pub_view AS SELECT a FROM pub_probe")
        check("SELECT pg_relation_is_publishable('pub_probe'), pg_relation_is_publishable('pg_catalog.pg_class'), "
              "pg_relation_is_publishable('pub_view'), pg_relation_is_publishable('pub_idx'), "
              "pg_relation_is_publishable(NULL), pg_relation_is_publishable('4294967295')")
        check("SELECT relname, pg_relation_is_publishable(oid), relpartbound FROM pg_class "
              "WHERE relname IN ('pub_probe','pub_child','pub_idx','pub_view') ORDER BY relname")
        check("SELECT oid,proname,prorettype FROM pg_catalog.pg_proc WHERE oid IN (2092,6121) ORDER BY oid")
        check("SELECT * FROM pg_catalog.pg_publication")
        check("SELECT * FROM pg_catalog.pg_publication_namespace")
        check("SELECT * FROM pg_catalog.pg_publication_rel")
        check("SELECT * FROM pg_catalog.pg_publication_rel WHERE oid = 1")
        check("SELECT array_upper('[3:5]={1,2,3}'::int[],1), array_upper('{}'::int[],1), "
              "array_upper(ARRAY[[1,2],[3,4]],2), array_upper(ARRAY[1],0), array_upper(ARRAY[1],2)")
        check("SELECT array_upper('2 1'::int2vector::int2[],1), '3 1'::int2vector::int2[]")
        check("CREATE TABLE picked (id int, relid oid, attrs int2vector)")
        check("INSERT INTO picked VALUES (1,'pub_probe'::regclass,'2 1'), (2,'pub_probe'::regclass,'3'), (3,NULL,NULL)")
        check("""SELECT id, CASE WHEN attrs IS NOT NULL THEN
                   (SELECT string_agg(attname, ', ') FROM generate_series(0, array_upper(p.attrs::int2[],1)) s,
                       pg_attribute WHERE attrelid=p.relid AND attnum=attrs[s])
                 ELSE NULL END FROM picked p ORDER BY id""")
        check("SELECT id, (SELECT sum(n) FROM generate_series(1,p.id) n) FROM picked p ORDER BY id")
        oid = "'pub_probe'::regclass"
        check(f"""SELECT pubname
     , NULL
     , NULL
FROM pg_catalog.pg_publication p
     JOIN pg_catalog.pg_publication_namespace pn ON p.oid = pn.pnpubid
     JOIN pg_catalog.pg_class pc ON pc.relnamespace = pn.pnnspid
WHERE pc.oid ={oid} and pg_catalog.pg_relation_is_publishable({oid})
UNION
SELECT pubname
     , pg_get_expr(pr.prqual, c.oid)
     , (CASE WHEN pr.prattrs IS NOT NULL THEN
         (SELECT string_agg(attname, ', ')
           FROM pg_catalog.generate_series(0, pg_catalog.array_upper(pr.prattrs::pg_catalog.int2[], 1)) s,
                pg_catalog.pg_attribute
          WHERE attrelid = pr.prrelid AND attnum = prattrs[s])
        ELSE NULL END) FROM pg_catalog.pg_publication p
     JOIN pg_catalog.pg_publication_rel pr ON p.oid = pr.prpubid
     JOIN pg_catalog.pg_class c ON c.oid = pr.prrelid
WHERE pr.prrelid = {oid}
UNION
SELECT pubname
     , NULL
     , NULL
FROM pg_catalog.pg_publication p
WHERE p.puballtables AND pg_catalog.pg_relation_is_publishable({oid})
ORDER BY 1;""")
        oid = "'pub_child'::regclass"
        check(f"""SELECT c.oid::pg_catalog.regclass
FROM pg_catalog.pg_class c, pg_catalog.pg_inherits i
WHERE c.oid = i.inhparent AND i.inhrelid = {oid}
  AND c.relkind != 'p' AND c.relkind != 'I'
ORDER BY inhseqno;""")
        oid = "'pub_probe'::regclass"
        check(f"""SELECT c.oid::pg_catalog.regclass, c.relkind, inhdetachpending, pg_catalog.pg_get_expr(c.relpartbound, c.oid)
FROM pg_catalog.pg_class c, pg_catalog.pg_inherits i
WHERE c.oid = i.inhrelid AND i.inhparent = {oid}
ORDER BY pg_catalog.pg_get_expr(c.relpartbound, c.oid) = 'DEFAULT', c.oid::pg_catalog.regclass::pg_catalog.text;""")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-publication-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'publication catalog observations matched PostgreSQL')


if __name__ == '__main__':
    main()
