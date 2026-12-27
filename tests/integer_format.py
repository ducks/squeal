"""Probe integer format masks against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '22003']
            results.append((sql, fields, rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for mask in ['9', '999', '9999999999', '9V9', '999v99', '9V999999999', '9V9999999999']:
            for value in [0, 1, -1, 2, -2, 3, 35, -35, 214748364, 2147483647, -2147483648]:
                power = len(mask.lower().partition('v')[2])
                scale = 10 ** power
                overflow = scale >= 2**31 or not -2**31 <= value * scale < 2**31
                check(f"SELECT to_char(({value})::int4, '{mask}')", '22003' if overflow else None)
        check("SELECT to_char(1, '')")
        check("SELECT to_char(NULL::int4, '99')")
        check("SELECT to_char(4::smallint, NULL::text)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-integer-format-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'integer format observations matched PostgreSQL')


if __name__ == '__main__':
    main()
