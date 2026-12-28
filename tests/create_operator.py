"""Check prefix and binary operators and privileges with PostgreSQL 18.7."""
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
            msgs = [(e['fields']['S'], e['fields']['M']) for e in events if e['tag'] == 'N']
            results.append((sql, fields if code is None else [], rows(events), code, msgs))

        op = "CREATE OPERATOR =#= (LEFTARG=integer,RIGHTARG=integer,FUNCTION=equal_test)"
        if setup:
            check("CREATE OPERATOR @! (RIGHTARG=int8,FUNCTION=factorial)")
            check("CREATE OPERATOR ## (LEFTARG=path,RIGHTARG=path,FUNCTION=path_inter)")
            check("CREATE OPERATOR #@# (LEFTARG=int,RIGHTARG=int,FUNCTION=int4pl)")
            check("CREATE ROLE operator_maker")
            check("CREATE FUNCTION equal_test(int,int) RETURNS bool AS "
                  "$$ SELECT $1=$2 $$ LANGUAGE sql IMMUTABLE")
            check("CREATE TYPE stage AS ENUM ('a', 'b')")
            check("CREATE FUNCTION is_open(stage,int) RETURNS bool AS "
                  "$$ SELECT NULL::bool $$ LANGUAGE sql IMMUTABLE")
            check("GRANT CREATE ON SCHEMA public TO operator_maker")
            check("REVOKE USAGE ON TYPE stage FROM PUBLIC")
            check("REVOKE EXECUTE ON FUNCTION equal_test(int,int) FROM PUBLIC")
            check("SET ROLE operator_maker")
            check("CREATE OPERATOR === (LEFTARG=stage,RIGHTARG=int,FUNCTION=is_open)", "42501")
            check(op, "42501")
            check("SELECT equal_test(1,2)", "42501")
            check("RESET ROLE")
            check("GRANT EXECUTE ON FUNCTION equal_test(int,int) TO operator_maker")
            check("SET ROLE operator_maker")
            check(op)
            check("SELECT equal_test(1,2)")
            check("RESET ROLE")
        check("SELECT @! 0, @! 7, @! 28, @! NULL::bigint")
        check("SELECT 3 #@# 7, 2 =#= 2, 2 =#= 1")
        check("SELECT '[(0,0),(2,2)]'::path ## '[(0,2),(2,0)]'::path, "
              "'[(0,0),(1,0)]'::path ## '[(2,2),(2,0)]'::path")
        check("SELECT oprowner::regrole FROM pg_operator WHERE oprname='=#='")
        check("SELECT false<>1 BETWEEN 0 AND 2, true<>-2 BETWEEN 1 AND 5")
        check("DO $$ DECLARE flag boolean; BEGIN EXECUTE 'SELECT 1 <> 2' INTO flag; "
              "RAISE INFO 'flag %',flag; END $$")
        if not setup:
            check("SET ROLE operator_maker")
            check("DROP OPERATOR =#= (int,int)")
            check("RESET ROLE")
            check("REVOKE CREATE ON SCHEMA public FROM operator_maker")
            check("REVOKE EXECUTE ON FUNCTION equal_test(int,int) FROM operator_maker")
            check("DROP ROLE operator_maker")
            check("DROP OPERATOR @! (NONE,int8)")
            check("DROP OPERATOR ## (path,path)")
            check("DROP OPERATOR #@# (int,int)")
    return results
def main():
    with tempfile.TemporaryDirectory(prefix='squeal-create-op-') as temp:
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
