"""Check policy, statistics and role metadata plus ordered ANY correlations."""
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
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        if not restart:
            check('CREATE ROLE viewer')
            check('CREATE SCHEMA archive')
            check('CREATE TABLE probes (id int, keys int[], roles oid[])')
            check("INSERT INTO probes VALUES (1,'{3,2,2,NULL}','{10,10}'),"
                  "(2,'{}','{}'),(3,NULL,NULL),(4,'{1,2,3,4}','{0}')")
            check('CREATE TABLE choices (k int, label text)')
            check("INSERT INTO choices VALUES (1,NULL), (2,'b'),(3,'a'),(2,'b'),(NULL,'x')")
        check("SELECT rolname,rolsuper,rolinherit,rolcreaterole,rolcreatedb,rolcanlogin,"
              "rolreplication,rolconnlimit,rolpassword,rolvaliduntil,rolbypassrls,rolconfig "
              "FROM pg_roles WHERE rolname IN ('tester','viewer') ORDER BY rolname")
        check("SELECT relname, oid, relkind FROM pg_class "
              "WHERE relname IN ('pg_roles','pg_policy','pg_statistic_ext') ORDER BY oid")
        check("SELECT 'public'::regnamespace, 'pg_catalog'::regnamespace::oid, "
              "2200::oid::regnamespace::text, 999999::oid::regnamespace::text")
        check("SELECT oid::regnamespace::text FROM pg_namespace WHERE nspname='archive'")
        check("SELECT 'archive'::regnamespace::text")
        check("SELECT 'nonexistent_schema'::regnamespace", '3F000')
        check("SELECT array_to_string('{a,NULL,b}'::text[],':'), "
              "array_to_string('{a,NULL,b}'::text[],':','missing'), "
              "array_to_string('{{1,2},{3,4}}'::int[],','), "
              "array_to_string('{}'::name[],','),array_to_string('{1,NULL}'::int[],',',NULL)")
        check("SELECT p.id,ARRAY(SELECT label FROM choices WHERE k=ANY(p.keys) ORDER BY 1) "
              "FROM probes p ORDER BY p.id")
        check("SELECT p.id,array_to_string(ARRAY(SELECT label FROM choices c WHERE c.k=ANY(p.keys) "
              "ORDER BY label DESC),',','missing') FROM probes p ORDER BY p.id")
        check("SELECT p.id, CASE WHEN p.roles='{0}' THEN NULL ELSE pg_catalog.array_to_string("
              "ARRAY(SELECT rolname FROM pg_catalog.pg_roles WHERE oid=ANY(p.roles) ORDER BY 1),',') END "
              "FROM probes p ORDER BY p.id")
        check("SELECT polname, polpermissive, CASE WHEN pol.polroles='{0}' THEN NULL ELSE "
              "pg_catalog.array_to_string(ARRAY(SELECT rolname FROM pg_catalog.pg_roles "
              "WHERE oid=ANY(pol.polroles) ORDER BY 1),',') END,pg_get_expr(polqual,polrelid), "
              "pg_get_expr(polwithcheck,polrelid),CASE polcmd WHEN 'r' THEN 'SELECT' END AS cmd "
              "FROM pg_catalog.pg_policy pol WHERE polrelid='16384' ORDER BY 1")
        check("SELECT oid,stxrelid::regclass,stxnamespace::regnamespace::text AS nsp,stxname,"
              "pg_get_statisticsobjdef_columns(oid),'d'=ANY(stxkind),stxstattarget "
              "FROM pg_statistic_ext WHERE stxrelid='16384' ORDER BY nsp,stxname")
        check('SELECT pg_get_statisticsobjdef_columns(0)')
        check('BEGIN')
        check('CREATE ROLE transient_viewer')
        check("SELECT rolname FROM pg_roles WHERE rolname='transient_viewer'")
        check('ROLLBACK')
        check("SELECT rolname FROM pg_roles WHERE rolname='transient_viewer'")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-policy-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'policy catalog observations matched PostgreSQL')
