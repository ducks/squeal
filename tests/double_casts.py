"""Check double precision cast on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((code, events[-1]['status']))
            else:
                notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
                results.append((notices, frames(e for e in events if e['tag'] != 'N')))

        check("CREATE TYPE wire64")
        check("CREATE FUNCTION wire64in(cstring) RETURNS wire64 IMMUTABLE STRICT LANGUAGE internal AS 'int8in'")
        check("CREATE FUNCTION wire64out(wire64) RETURNS cstring IMMUTABLE STRICT LANGUAGE internal AS 'int8out'")
        check("CREATE TYPE wire64 (INPUT=wire64in, OUTPUT=wire64out, LIKE=float8)")
        check("CREATE CAST (wire64 AS bigint) WITHOUT FUNCTION")
        check("CREATE CAST (bigint AS wire64) WITHOUT FUNCTION")
        check("CREATE CAST (wire64 AS float8) WITHOUT FUNCTION")
        check("CREATE CAST (float8 AS wire64) WITHOUT FUNCTION")
        check("SELECT 1::float8::wire64::bigint, '-0'::float8::wire64::bigint")
        check("SELECT float8send(1::bigint::wire64::float8)")
        check("SELECT float8send('9221120237041090561'::bigint::wire64::float8)")
        check("SELECT float8send(x'8000000000000001'::bigint::wire64::float8)")
        check("SELECT float8send('4607182418800017408'::wire64::float8)")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'double precision cast checks matched PostgreSQL')
