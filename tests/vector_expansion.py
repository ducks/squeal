"""Compare target-list expansion, padding and catalog vector metadata."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from regress_module import MODULE
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert not error_code(events), (sql, events[:3])
            fields = [(c['name'], c['oid'], c['modifier'], c['length'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, frames([e for e in events if e['tag'] != 'T'])))

        check("SELECT unnest('1 2 3'::int2vector)")
        check("SELECT * FROM unnest('0 10 4294967295'::oidvector) AS v(n)")
        check("SELECT unnest(ARRAY[1,NULL,3]), unnest(ARRAY['a','b']::text[])")
        check("SELECT unnest(NULL::int[]), unnest('{}'::int[])")
        check("SELECT unnest(ARRAY[[1,2],[3,4]]), unnest('[0:1]={9,8}'::int[])")
        check("CREATE TABLE v(id int, a int2vector, b oidvector)")
        check("INSERT INTO v VALUES (1,'1 2 3','23 24'),(2,NULL,'17'),(3,'',''),(4,'7','8 9')")
        check("SELECT id, unnest(a) AS n, unnest(b) AS t FROM v ORDER BY 1,2,3")
        check("SELECT *, pg_catalog.unnest(b) AS n FROM v WHERE id>1 ORDER BY 1,n")
        check("SELECT id, unnest(ARRAY[10/(id-1)]) FROM v WHERE id>1 ORDER BY 1")
        check("SELECT id, unnest(a), unnest(b) FROM v ORDER BY 1,2 LIMIT 3 OFFSET 1")
        check("SELECT x.id,x.n,x.t FROM (SELECT id,unnest(a) n,unnest(b) t FROM v WHERE id<4) x ORDER BY 1,2")
        check("SELECT indexrelid,unnest(indkey),unnest(indclass),unnest(indcollation) "
              "FROM pg_index WHERE indexrelid IN (2670,2690,2697) ORDER BY 1")
        path = ROOT / '.cache/core-reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql'
        check("SELECT c.oid,c.opcname,c.opcintype,c.opcdefault,f.oid,f.opfname "
              "FROM pg_opclass c JOIN pg_opfamily f ON c.opcfamily=f.oid WHERE c.oid=1981")
        check("SELECT indclass FROM pg_index WHERE indexrelid='pg_aggregate_fnoid_index'::regclass")
        check(f"CREATE FUNCTION binary_coercible(oid,oid) RETURNS bool AS '{MODULE}', "
              "'binary_coercible' LANGUAGE C STRICT STABLE PARALLEL SAFE")
        for line in (1383,1396,1422):
            sql = '\n'.join(path.read_text().splitlines()[line-1:]).split(';', 1)[0]
            assert sql.startswith('SELECT indexrelid') and 'unnest(indclass)' in sql
            check(sql)
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-vector-expansion-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(root / 'native', root, extra=['--regress-module', str(MODULE)])
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'vector expansion checks matched PostgreSQL')
