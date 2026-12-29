"""Compare logarithm overloads, decimal scales and domain diagnostics with PostgreSQL."""
from contextlib import closing
from itertools import product
from pathlib import Path
from random import Random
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
            assert error_code(events) == code, (sql, events)
            if code:
                fields = next(e['fields'] for e in events if e['tag'] == 'E')
                value = (code, fields['M'], fields.get('W'), events[-1]['status'])
            else:
                value = frames(events)
            results.append((sql, value))

        for number in ['1', '2', '0.5', '0.9', '0.91', '1.1', '0.9999', '1.000001',
                       '0.9999999999999999999999999999999999999999999999',
                       '1.0000000000000000000000000000000000000000000001',
                       '1.2345678e-28', '0.349873948359354029493948309745709580730482050975',
                       '9.999999999999999999', '10.00000000000000001',
                       '1234.567890123456789', '5.80397490724e5', '9.342536355e34',
                       '1e400', '1e-180', '1.00', 'Inf', 'NaN']:
            x = f"'{number}'::numeric"
            check(f"SELECT ln({x}), log({x}), log10({x})")
        for base, x in product(['0.0001', '0.99923', '1.000016', '3.1954752e47', '10', 'inf', 'nan'],
                               ['1.23e-89', '1', '1.234', '6.4689e45', '0.99999', 'inf', 'nan']):
            check(f"SELECT log('{base}'::numeric, '{x}'::numeric)")
        for number in ['2', '5.5::float4', '3.125::float8', "'42'", '17.5::numeric(5,2)']:
            check(f'SELECT ln({number}), log({number}), log10({number})')
        check('SELECT log(2,8), log(10,100::numeric), log(10.0,100)')
        check('SELECT ln(NULL::numeric),log(NULL::numeric),log(NULL::numeric,0)')
        check("SELECT log(1.0,12.34)", '22012')
        for x in ['0', '-1', '-inf']:
            for name in ['ln', 'log', 'log10']:
                check(f"SELECT {name}('{x}'::numeric)", '2201E')
            check(f"SELECT log('{x}'::numeric,'10')", '2201E')
            check(f"SELECT log('10'::numeric,'{x}')", '2201E')
        check("SELECT log('nan'::numeric,'-1'),log('0'::numeric,'nan')")
        check("SELECT log(0,'-inf'::numeric)", '2201E')
        check("SELECT log(0,-1.0)", '2201E')
        check("SELECT log(1.0,'inf'::numeric),ln(1e3000)")
        check("SELECT ln(1e-1001),log(10,1e-1001)")
        check("SELECT log(v) FROM (VALUES (-1.0),(1.0)) t(v)", "2201E")
        check("SELECT log10(-1.0)", "2201E")
        rng = Random(1355)
        for _ in range(200):
            x = f"{rng.randrange(1, 10**16)}e{rng.randrange(-95, 40)}"
            y = f"{rng.randrange(1, 10**16)}e{rng.randrange(-55, 30)}"
            check(f"SELECT log({x},{y}), ln({x}), log10({y})")
        for fmt in [0, 1]:
            response = _conversation(client, 'SELECT ln($1), log(2,$1)', 1700, b'0.99999', 0, fmt)
            results.append((fmt, response))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(root / 'store', root)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'logarithm checks matched PostgreSQL')
