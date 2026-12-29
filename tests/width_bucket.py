"""Check width_bucket on PostgreSQL's simple query protocol."""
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
                message = next(e["fields"]["M"] for e in events if e["tag"] == "E")
                results.append((code, message, events[-1]['status']))
            else:
                results.append(frames(events))

        for ty in ('numeric', 'float8'):
            check(f"SELECT width_bucket(i::{ty}, -5, 15, 4), "
                  f"width_bucket(i::{ty}, 15, -5, 4) FROM generate_series(-6, 16) i")
            check(f"SELECT width_bucket(0, -1e100::{ty}, 1, 10), "
                  f"width_bucket(1, 1e100::{ty}, 0, 10)")
            check(f"SELECT width_bucket(1::{ty}, 0, 2, 2147483647)")
            check(f"SELECT width_bucket(NULL::{ty}, 0, 0, 0)")
            check(f"SELECT width_bucket(0::{ty}, 0, 1, 0)", "2201G")
            check(f"SELECT width_bucket(1::{ty}, 1, 1, 2)", "2201G")
            check(f"SELECT width_bucket('NaN'::{ty}, 1, 2, 2)", "2201G")
            check(f"SELECT width_bucket(0::{ty}, 1, 0, 2147483647)", "22003")
        check("SELECT width_bucket(0.499999999999999999999999, 0, 1, 2), "
              "width_bucket(0.500000000000000000000001, 1, 0, 2)")
        check("SELECT width_bucket(0::float8, -1e308::float8, 1e308::float8, 8)")
        check("SELECT width_bucket('Infinity'::float8, 1, 2, 5)")
        check("SELECT width_bucket(1, 0, '-Infinity'::float8, 5)", "2201G")
        check("SELECT width_bucket(1, 0, 2, 4::smallint)")
        check("SELECT width_bucket(0.5::numeric(3,2), 0, 1, 2)")
        check("SELECT width_bucket(0.5::float4, 0.0, 1.0, 2)")
        check("SELECT width_bucket(9007199254740992, 0, 9007199254740993, 3)")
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
        print(len(actual), 'width_bucket checks matched PostgreSQL')
