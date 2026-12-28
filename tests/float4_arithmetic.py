"""Compare float4 arithmetic with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields if code is None else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SELECT 'Infinity'::real + 100.0, '42'::real / 'Infinity'::real")
        check("SELECT 'NaN'::real / '0', 'Infinity'::real / 'Infinity'::real")
        check("SELECT @x AS magnitude FROM (VALUES (1::real), (-3::real)) t(x)")
        check("SELECT 7::real / '3', 4::real - '4', 1::real + 2::real")
        check("SELECT 1::real + 2, 1::real / 2::float8, 1::real - 1.5")
        check("SELECT float4send('5e-20'::real), float4send('-0'::real), float4send(NULL::real)")
        check("SELECT NULL::real / '0', 1::real + NULL::real")
        check("SELECT 1::real / '0'", '22012')
        check("SELECT '3e38'::real + '3e38'::real", '22003')
        check("SELECT '1e-30'::real / '1e30'::real", '22003')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'float4 arithmetic observations matched PostgreSQL')


if __name__ == '__main__':
    main()
