"""Check numeric functions on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import random
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                message = next(e['fields']['M'] for e in events if e['tag'] == 'E')
                results.append((sql, code, message, events[-1]['status']))
            else:
                results.append((sql, frames(events)))

        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/numeric.sql'
        sql = source.read_text()
        for start in ("SELECT a, b, gcd(", "SELECT a,b, lcm("):
            offset = sql.index(start)
            check(sql[offset:sql.index(';', offset) + 1])
        check("SELECT gcd(0.00,0.000), lcm(0.0,2.50), gcd(-0.125,0.1)")
        check("SELECT gcd(6::numeric(5,2),4), lcm('0.8',0.12), gcd(NULL,1.5)")
        check("SELECT factorial(NULL), pg_lsn(NULL::numeric), lcm(NULL,1.2)")
        for n in (0, 1, 4, 15, 100, 1000):
            check(f"SELECT factorial({n})")
        for n in (-4, 32178, 100000, 9223372036854775807):
            check(f"SELECT factorial({n})", "22003")
        check("SELECT factorial('7'), pg_catalog.factorial(3::int2)")
        check("SELECT pg_lsn('0/FF'), pg_lsn('1/0'::text), pg_catalog.pg_lsn(42)")
        for value in ("23783416", "0", "18446744073709551615", "-0.49", "0.5",
                      "4294967295.5", "18446744073709551615.49"):
            check(f"SELECT pg_lsn('{value}'::numeric)")
        for value in ("-1", "-0.5", "18446744073709551616", "18446744073709551615.5"):
            check(f"SELECT pg_lsn('{value}'::numeric)", "22023")
        for value in ("NaN", "Infinity", "-Infinity"):
            check(f"SELECT pg_lsn('{value}'::numeric)", "0A000")
        check("SELECT lcm(9999 * (10::numeric)^131068 + (10::numeric^131068 - 1), 2)", "22003")
        check("SELECT length(factorial(32177)::text)")
        rng = random.Random(367)
        for _ in range(50):
            x = f"{rng.randrange(-10**30,10**30)}e-{rng.randrange(12)}"
            y = f"{rng.randrange(-10**32,10**32)}e-{rng.randrange(12)}"
            check(f"SELECT gcd({x},{y}),lcm({x},{y})")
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
        print(len(actual), 'numeric functions checks matched PostgreSQL')
