"""Check floating values on PostgreSQL's simple query protocol."""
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
                results.append(frames(events))

        check("SELECT x+0.0::float8 FROM (VALUES (-3),(0.5),(1::float8)) v(x)")
        check("SELECT erf(x) FROM (VALUES (0.0),(1.0::float8),(-1)) v(x)")
        check("SELECT atan2d(y,x) FROM (SELECT 10*cosd(a), 10*sind(a) FROM generate_series(0,360,90) AS t(a)) s(x,y)")
        check("SELECT atand(x) FROM (VALUES ('-Infinity'::float8),(-1),(0),(1),('Infinity'::float8)) t(x)")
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
        print(len(actual), 'floating values checks matched PostgreSQL')
