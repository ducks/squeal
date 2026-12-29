"""Compare decimal boundaries on live Squeal and PostgreSQL 18.7 servers."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, error_code(events))
            if code:
                message = next(e['fields']['M'] for e in events if e['tag'] == 'E')
                results.append((sql, code, message))
            else:
                results.append((sql, frames(events)))

        for fn in ('round', 'trunc'):
            for places in (-131071, -131072, -131073, -1000000):
                check(f"SELECT {fn}(4.5e131071,{places})")
            for places in (16381, 16382, 16383, 1000000):
                check(f"SELECT {fn}(5e-16383,{places})")
        check("SELECT round(4.4e131071,-131071) = 4e131071")
        check("SELECT trunc(9.9e131071,-131071) = 9e131071")
        check("SELECT 1e131071 + 1e-16383, -9e131071 + 1")
        check("SELECT trim_scale((0.1 - 2e-16383) * (0.1 - 3e-16383))")
        check("SELECT 5e-16383 * 0.1, -5e-16383 * 0.1, 0e-16383 * 0.0")
        check("SELECT 8e9000 - div(8e18000 - 1, 9e9000 - 1) * 9")
        check("SELECT (i / (10::numeric ^ 131071))::numeric(1,0) "
              "FROM generate_series(6 * (10::numeric ^ 131071), "
              "9 * (10::numeric ^ 131071), 10::numeric ^ 131071) AS a(i)")
        check("SELECT (-10::numeric)^131071, 0.1::numeric ^ (-131071)")
        check("SELECT to_char(1.2345e131071,'9.999EEEE'), to_char(-1.2345e-16379,'9.999EEEE')")
        for expr in ["round(5.5e131071,-131072)", "9e131071 + 1e131071",
                     "9e131071 * 2", "10::numeric ^ 131072",
                     "'1e131072'::numeric", "'1e-16384'::numeric"]:
            check("SELECT " + expr, "22003")

        for value in (b'1e131071', b'-5e-16383', b'-' + b'9' * 131072 + b'.' + b'7' * 16383):
            for fmt in (0, 1):
                result = _conversation(client, 'SELECT $1::numeric', 1700, value, 0, fmt)
                results.append(((len(value), fmt), result))
    return results


def limits(port):
    with closing(Client(port)) as client:
        for expr in ["(1e40000 - 1) * 2", "div(1e40000, 3)", "sqrt(1e40000)"]:
            assert error_code(query(client, 'SELECT ' + expr)) == '54000', expr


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
            limits(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left[0], str(left[1:])[:150], str(right[1:])[:150])
        print(len(actual), 'large decimal comparisons matched PostgreSQL and Squeal limits passed')
