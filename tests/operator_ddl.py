"""Check binary operators, reversible ALTER options and persisted peer links."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, setup):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        catalog = ("SELECT oprname, oprcanmerge, oprcanhash, oprcode, oprrest, oprjoin,"
                   "pg_describe_object('pg_operator'::regclass,oprcom,0) AS reverse "
                   "FROM pg_operator WHERE oprname IN ('#=#','!=#') ORDER BY 1")
        deps = ("SELECT pg_describe_object(refclassid,refobjid,refobjsubid) AS ref "
                "FROM pg_depend WHERE classid='pg_operator'::regclass "
                "AND objid='#=#(integer,integer)'::regoperator ORDER BY 1")
        if setup:
            check("CREATE FUNCTION same(int,int) RETURNS boolean LANGUAGE sql "
                  "STRICT IMMUTABLE AS $$ SELECT $1 = $2 $$")
            check("CREATE FUNCTION diff(int,int) RETURNS boolean LANGUAGE sql "
                  "STRICT IMMUTABLE AS $$ SELECT $1 <> $2 $$")
            check("CREATE FUNCTION sel(internal,oid,internal,int) RETURNS float8 "
                  "LANGUAGE internal STABLE STRICT AS 'contsel'")
            check("CREATE OPERATOR #=# (LEFTARG=int,RIGHTARG=int,FUNCTION=same,"
                  "COMMUTATOR = #=#,NEGATOR = !=#, RESTRICT=sel)")
            check("CREATE OPERATOR !=# (LEFTARG=int,RIGHTARG=int,FUNCTION=diff,"
                  "COMMUTATOR = !=#)")
            check(deps)
            check("DROP FUNCTION same(integer,integer)", "2BP01")
            check("DROP FUNCTION sel(internal,oid,internal,int)", "2BP01")
            check("BEGIN")
            check("ALTER OPERATOR #=# (int,int) SET (RESTRICT=NONE,HASHES)")
            check(catalog)
            check(deps)
            check("ROLLBACK")
            check(catalog)
            check("ALTER OPERATOR #=# (int,int) SET (JOIN=contjoinsel,MERGES)")
            check("ALTER OPERATOR #=# (int,int) SET (MERGES=false)", "42P13")
            check("ALTER OPERATOR #=# (int,int) SET (JOIN=absent)", "42883")
            check("CREATE ROLE guest_op")
            check("SET SESSION AUTHORIZATION guest_op")
            check("RESET ROLE")
            check("RESET ALL")
            check("ALTER OPERATOR #=# (int,int) SET (HASHES)", "42501")
            check("RESET SESSION AUTHORIZATION")
            check("DROP ROLE guest_op")
        check(catalog)
        check(deps)
        check("SELECT 4 #=# 4, 4 !=# 4, 4 OPERATOR(public.#=#) 5, NULL::int #=# 4")
        if not setup:
            check("DROP OPERATOR #=# (int,int)")
            check("DROP FUNCTION same(int,int)")
            check("DROP FUNCTION sel(internal,oid,internal,int)")
            check(catalog)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-operators-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = [observe(pg.port, setup) for setup in (True, False)]
        finally:
            pg.kill()
        for setup, want in zip((True, False), expected, strict=True):
            server = Server(base / 'store', base)
            try:
                actual = observe(server.port, setup)
            finally:
                server.kill()
            for left, right in zip(want, actual, strict=True):
                assert left == right, (left, right)
        print(sum(map(len, expected)), 'operator checks matched PostgreSQL')


if __name__ == '__main__':
    main()
