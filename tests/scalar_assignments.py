"""Scalar PL/pgSQL initialization, generated inputs and query cardinality."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


DEFINITIONS = [
    """CREATE FUNCTION ceiling_check(bound int) RETURNS boolean LANGUAGE plpgsql AS $$
       DECLARE
         n int := bound + 1;  -- a declared scalar referenced in a series
         divisor float8 := 1.25;
         ok boolean;
       BEGIN
         ok := (
           WITH points AS (
             SELECT j * 2 AS x FROM generate_series(1, n) j ORDER BY 1
           )
           SELECT max(x) < n * divisor + 4 FROM points
         );
         RETURN ok;
       END $$""",
    """CREATE FUNCTION adjust(delta int) RETURNS int LANGUAGE plpgsql AS $$
       DECLARE initial int DEFAULT delta + 2; answer int = initial;
       BEGIN
         IF delta > 0 THEN answer := (SELECT answer + $1);
         ELSE answer = (SELECT 1 WHERE false);
         END IF;
         RETURN answer;
       END $$""",
    """CREATE FUNCTION single_row(n int) RETURNS int LANGUAGE plpgsql AS $$
       DECLARE result int;
       BEGIN result := (SELECT x FROM generate_series(1,n) x); RETURN result; END $$""",
    """CREATE FUNCTION init_only(a float8) RETURNS float8 LANGUAGE plpgsql AS $$
       DECLARE factor float8 := 2.5; answer float8 DEFAULT factor * a;
       BEGIN RETURN answer; END $$""",
]

CALLS = [
    "SELECT ceiling_check(2), ceiling_check(8), ceiling_check(-1)",
    "SELECT ceiling_check(3) OR ceiling_check(2)",
    "SELECT ceiling_check(i) FROM generate_series(0,15) i ORDER BY i",
    "SELECT adjust(4), adjust(-1), adjust(NULL)",
    "SELECT single_row(0), single_row(1)",
    "SELECT single_row(2)",
    "SELECT init_only(3::float8), init_only(NULL::float8)",
]


def observe(port, statements):
    with closing(NamedClient(port)) as client:
        for sql in statements:
            result = query(client, sql)
            code = error_code(result)
            assert code == ('21000' if sql == 'SELECT single_row(2)' else None), (sql, result[:3])
            yield sql, rows(result), code


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='scalar-assignments-') as tmp:
        root = Path(tmp)
        ref = reference(root)
        try:
            expected = list(observe(ref.port, DEFINITIONS + CALLS + CALLS))
        finally:
            ref.kill()
        actual = []
        for statements in (DEFINITIONS + CALLS, CALLS):
            server = Server(root / 'native', root)
            try:
                actual.extend(observe(server.port, statements))
            finally:
                server.kill()
        server = Server(root / 'native', root)
        try:
            with closing(NamedClient(server.port)) as client:
                for expr, expected_code in [
                    ('SELECT 1, 2', '42601'),
                    ('SELECT amount FROM generate_series(1,2) amount', '42702'),
                    ('SELECT 1 FROM unavailable', '0A000'),
                    ('SELECT $1', '0A000'),
                ]:
                    sql = f"""CREATE FUNCTION bad_local() RETURNS int LANGUAGE plpgsql AS $$
                            DECLARE amount int; BEGIN
                              amount := ({expr}); RETURN amount;
                            END $$"""
                    events = query(client, sql)
                    assert error_code(events) == expected_code, (sql, events)
        finally:
            server.kill()
        for got, want in zip(actual, expected, strict=True):
            assert got == want, (got, want)
        print(len(actual), 'scalar assignment statements matched PostgreSQL before and after restart')
