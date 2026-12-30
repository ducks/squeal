"""Compare linked base-type operators and built-in resolution after restart."""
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

        def reject(sql, code):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            records.append((sql, [], code))

        if not restart:
            check("CREATE TYPE token")
            check("CREATE FUNCTION token_in(cstring) RETURNS token LANGUAGE internal IMMUTABLE STRICT AS 'int4in'")
            check("CREATE FUNCTION token_out(token) RETURNS cstring LANGUAGE internal IMMUTABLE STRICT AS 'int4out'")
            check("CREATE TYPE token (input=token_in, output=token_out, like=int4)")
            check("CREATE CAST (int AS token) WITHOUT FUNCTION")
            check("CREATE CAST (token AS int) WITHOUT FUNCTION")
            reject("SELECT 1::token = 1::token", "42883")
            reject("SELECT 1::token IN (1::token, 2::token)", "42883")
            check("CREATE FUNCTION same_token(token,token) RETURNS bool AS "
                  "$$ SELECT coalesce($1::int,0) = coalesce($2::int,0) $$ LANGUAGE sql IMMUTABLE")
            check("CREATE FUNCTION different_token(token,token) RETURNS bool AS "
                  "$$ SELECT NOT same_token($1,$2) $$ LANGUAGE sql IMMUTABLE")
            for op, neg, proc in [('=', '<>', 'same_token'), ('<>', '=', 'different_token')]:
                check(f"CREATE OPERATOR {op} (LEFTARG=token,RIGHTARG=token,PROCEDURE={proc}, "
                      f"COMMUTATOR = {op}, NEGATOR = {neg}, RESTRICT=eqsel, JOIN=eqjoinsel, MERGES)")
        check("SELECT 2::token = 2::token, 1::token <> 1::token, 1::token != 3::token")
        check("SELECT NULL::token = 0::token, NULL::token <> 2::token")
        check("SELECT 1=1, 3<>2, true=false, 'a'::text='b'::text")
        check("SELECT 1::token = '1', '2' <> 1::token")
        for size in (1, 2, 8, 9, 16):
            for first in ("NULL", "0", "4"):
                items = ", ".join([first + "::token"] + [f"{i}::token" for i in range(1,size)])
                for op in ("IN", "NOT IN"):
                    check(f"SELECT NULL::token {op} ({items}), 0::token {op} ({items}), "
                          f"3::token {op} ({items}), 50::token {op} ({items})")
        check("SELECT 0::token IN (NULL, '4'), NULL::token NOT IN ('0', '5')")
        check("BEGIN")
        check("DROP OPERATOR = (token, token)")
        reject("SELECT 1::token = 1::token", "42883")
        check("ROLLBACK")
        check("BEGIN")
        check("CREATE OR REPLACE FUNCTION same_token(token,token) RETURNS bool AS "
              "$$ SELECT $1::int = $2::int $$ LANGUAGE sql IMMUTABLE")
        check("SELECT NULL::token IN (0::token, NULL::token), 2::token NOT IN (1::token, NULL::token)")
        check("ROLLBACK")
        check("SELECT 1::token = 1::token")
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-base-operators-') as temp:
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
            print(layout, len(actual), 'base operator observations matched PostgreSQL')
