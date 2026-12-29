"""Compare SQL number pictures with pinned PostgreSQL, including wire metadata."""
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
                fields = next(e["fields"] for e in events if e["tag"] == "E")
                results.append((sql, code, fields["M"], fields.get("D")))
            else:
                results.append((sql, frames(events)))

        for ty in ("numeric", "float4", "float8"):
            for mask in ("FM9999.99", "MI999G999D999", "9.999EEEE", "99999V99", "fmrn"):
                check(f"SELECT to_char(1234.56::{ty},'{mask}'),to_char((-0.25)::{ty},'{mask}')")
        for mask in ("FMS9999.999", "FM0999.099", "9999.99PR", '9 "literal" 999.999'):
            check(f"SELECT to_char(-12.345::numeric(6,3),'{mask}'),to_char(0.0,'{mask}')")
        check("SELECT to_char(9007199254740992.995, 'FM9999999999999999.00')")
        check("SELECT to_char(0.000012345, '9.999EEEE')")
        check("SELECT to_char(NULL::numeric, '99'),to_number(NULL,'99'),to_number('42','')")
        for value, mask in [('-1,234.050','9G999D999'), ('<232.20>','999.99PR'),
                            ('5.30-', 'FM9.999MI'), ('$1,234.56', 'L99,999.99'),
                            ('42nd', '99th'), ('123456','99999V99'), ('.01','FM9.99'),
                            ('1 2 . 3', '9 9 . 9'), ('cMxiV','RN'), ('  XIV', '  RN')]:
            check(f"SELECT to_number('{value}', '{mask}')")
        check("SELECT to_char(-0.10,'S99.99'), to_char(0.0,'99.'), to_char(100.0,'FM999.')")
        check("SELECT to_char(1.23,'FM9.99EEEE')", "42601")
        check("SELECT to_char('NaN'::numeric,'999TH')", "22P02")
        for first in range(1, 4000, 50):
            last = min(first + 49, 3999)
            check(f"SELECT to_number(to_char(i,'RN'),'RN') FROM generate_series({first},{last}) i")
        for bad in ('VV', 'CCM', 'MMMM', 'ivI', 'qiv', '', ' '):
            check(f"SELECT to_number('{bad}', 'RN')", '22P02')
        for bad in ('RNRN', 'MIRN'):
            check(f"SELECT to_number('IV', '{bad}')", '42601')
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
        print(len(actual), 'number picture checks matched PostgreSQL')
