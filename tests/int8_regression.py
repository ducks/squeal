"""Compare integer bit operations, casts and formatted output with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c["name"], c["oid"], c["modifier"]) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E']
            records.append((sql, code, messages, None if code else fields, rows(events)))

        for ty, low in [('int2', -32768), ('int4', -2147483648), ('int8', -9223372036854775808)]:
            check(f"SELECT ~'{low}'::{ty}, ~NULL::{ty}, '{low}'::{ty} # '3'")
            for other in ('int2','int4','int8'):
                x, y = f"'{low}'::{ty}", f"'-123'::{other}"
                check(f"SELECT {x} & {y}, {x} | {y}, {x} # {y}, {x} # NULL::{other}")
        check("SELECT CAST('42'::int2 AS bigint), CAST(1 + 2 AS integer)")
        check("SELECT CAST('40000'::int8 AS smallint)", '22003')
        check("SELECT CAST('4294967296'::bigint AS oid)", '22003')
        check("SELECT CAST(x AS int2), float8(x) FROM (VALUES (123::int8)) t(x)")
        check("SELECT float8(123), float8('1.25'), float8(NULL)")
        for mask in ['FM9.00', '09.00', '999.99', 'FM999.90', 'FM999.09',
                     'FM999MI', 'FM999PL', '9G999D00', '9,999.99', 'FM9999.999', 'FMS9999', '0000',
                     '9999S', '9999PR', '9999MI', 'SG9999th', 'FM9999THPR',
                     '9999PL', 'L9999', '9.99EEEE', 'FMRN', 'rn', '9999V99',
                     '99 "units" 99']:
            for n in (0, -42, 11, 101, 1234):
                check(f"SELECT to_char(({n})::bigint, '{mask}')")
        check("SELECT to_char('9223372036854775807'::bigint, '9V9')", '22003')
        check("SELECT to_char('9223372036854775807'::bigint, '9999999999999999999')")
        check("SELECT to_char('-9223372036854775808'::bigint, '9999999999999999999')")
    return records


def main():
    with tempfile.TemporaryDirectory() as root:
        base = Path(root)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for a, b in zip(actual, expected, strict=True):
            assert a == b, (a,b)
        print(len(actual), 'integer bitwise, cast and format comparisons passed')


if __name__ == '__main__':
    main()
