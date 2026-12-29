"""Check numeric power on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import random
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
                message = next(e['fields']['M'] for e in events if e['tag'] == 'E')
                results.append((sql, code, message, events[-1]['status']))
            else:
                results.append((sql, frames(events)))

        check("SELECT 0^0.0,0^0.5,0^1.0,1^0.5,2^3.0,(-2)^3.0")
        check("SELECT 2.00^3,112^7.0,0.0^1.00")
        check("SELECT 0^0+0^1+0^0.0+0^0.5")
        check("SELECT 0.0 ^ (-1)", "2201F")

        for base, exponent in [
            ('0.0', '0.001'), ('-1', '2147483648'), ('-1', '1000000000000001'),
            ('-2.5', '-3'), ('-2.5', '-4'), ('0.12', '-25'), ('0.5678', '-85'),
            ('3.789', '35.0000000000000000'), ('1.234', '5678'),
            ('1.000000000123', '-2147483648'), ('10.0', '-2147483648'),
            ('0.9999999999', '23300000000000'), ('0.9999999999', '70000000000000'),
            ('12.3', '45.6'), ('12.3', '-45.6'), ('32.1', '9.8'), ('32.1', '-9.8'),
            ('1.0000000000000000000001', '0.100000000001'),
            ('0.000000000000000000001', '0.001'), ('0.25', '-0.5'),
        ]:
            x, y = f"'{base}'::numeric", f"'{exponent}'::numeric"
            check(f"SELECT power({x}, {y}), {x} ^ {y}")
        check("SELECT n, 10.0 ^ n FROM generate_series(-20,20) n")
        check("SELECT round(((1 - 1.500012345678e-1000) ^ 1.45e1003) * 1e1000)")
        check("SELECT power(-2.0,-1.5)", "2201F")
        check("SELECT (-12.34) ^ 1.2", "2201F")
        check("SELECT 10.0 ^ 2147483647", "22003")
        check("SELECT 100.0 ^ 5000.1", "22003")
        check("SELECT NULL::numeric ^ 0, power(0.0, NULL::numeric)")
        for n in ('0.00123', '1.0', '2.50', '123456789.125'):
            check(f"SELECT power(10.0, ln(round({n},200)))")
        rng = random.Random(361)
        for _ in range(100):
            base = f"{rng.randrange(100)}.{rng.randrange(1, 100000):05}"
            y = f"{rng.randrange(-24,25)}.{rng.randrange(1,100):02}"
            check(f"SELECT power({base},{y}),{base} ^ ({rng.randrange(-100,101)})")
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
        print(len(actual), 'numeric power checks matched PostgreSQL')
