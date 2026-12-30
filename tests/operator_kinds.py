"""Compare operator catalog signatures, peers and sanity checks with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from regress_module import MODULE
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def sanity_queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql').read_text()
    checks = [s for s in re.findall(r'^SELECT [^;]+;', sql, re.MULTILINE) if 'o1.oprkind' in s]
    assert len(checks) == 9
    return checks


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert not error_code(events), (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        check(f"CREATE FUNCTION binary_coercible(oid,oid) RETURNS bool AS '{MODULE}', "
              "'binary_coercible' LANGUAGE C STRICT STABLE PARALLEL SAFE")
        for sql in sanity_queries():
            check(sql)
        check("SELECT * FROM pg_operator WHERE oid BETWEEN 410 AND 415 ORDER BY oid")
        check("SELECT a.*, b.oprname, n.oprname FROM pg_operator a "
              "JOIN pg_operator b ON a.oprcom=b.oid JOIN pg_operator n ON a.oprnegate=n.oid "
              "WHERE a.oid BETWEEN 410 AND 415 ORDER BY a.oid")
        check("CREATE OPERATOR @! (RIGHTARG=int8, FUNCTION=factorial)")
        check("CREATE OPERATOR ## (LEFTARG=int8, RIGHTARG=int8, FUNCTION=int8eq, COMMUTATOR = ##)")
        check("CREATE FUNCTION same(int,int) RETURNS bool LANGUAGE SQL "
              "STRICT IMMUTABLE AS 'SELECT $1=$2'")
        check("CREATE OPERATOR #=# (LEFTARG=int, RIGHTARG=int, FUNCTION=same, "
              "COMMUTATOR = #=#, NEGATOR = !=#)")
        catalog = ("SELECT tableoid, oprname, oprnamespace, oprkind, "
                   "oprleft, oprright, oprresult, oprcode, oprcom=oid AS self_link, "
                   "oprnegate<>0 AS has_negator FROM pg_operator "
                   "WHERE oprnamespace=2200 ORDER BY oprname")
        check(catalog)
        check("BEGIN")
        check("DROP OPERATOR @! (NONE,int8)")
        check(catalog)
        check("ROLLBACK")
        check(catalog)
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-operator-kinds-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base, extra=['--regress-module', str(MODULE)])
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'operator catalog observations matched PostgreSQL')
