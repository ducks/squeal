"""Compare decimal division, precision and rounding on both wire protocols."""
from contextlib import closing
from itertools import product
from pathlib import Path
import random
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
                results.append((sql, code, fields['M'], events[-1]['status']))
            else:
                results.append((sql, frames(events)))

        check("SELECT 1/3, 1.0/3, 1/3.0, 1.00000000000000000000001/3.00, 1.0/'3'")
        check("SELECT div(1,2), mod(-5,3), mod(-5.0,3), 1.0/NULL, round(10,2)")
        check("SELECT round(1.25::numeric(3,2),1), trunc(-0.75::numeric(3,2),0)")
        check("SELECT round(2.5::float8), round(2.5), round(-2.5), round(NULL::numeric), trunc(1.2,NULL)")
        check("SELECT round(99.99, -100000), trunc(0.005, 1000), round('inf'::numeric, 999999)")
        check("SELECT 1e-1000 / 3.0, 5e-1001 / 1.0, -5e-1001 / 1.0, 1.0 / 1e1000")
        check("SELECT div(-9999999999999999999999,1000000000000000000000), "
              "mod(-9999999999999999999999,1000000000000000000000)")
        check("SELECT 12345678901234567890 / 0.000000000000000000000003")
        check("SELECT 2::numeric(5,3) / 5::numeric(6,2), 3::numeric % 0.00100")
        check("CREATE TABLE quantities(x numeric(210,10), y numeric(210,10))")
        check("INSERT INTO quantities VALUES (1,3), (-13.32,1.03), (0,NULL)")
        check("SELECT round(x/y,80), x%y, trunc(x/y,10) FROM quantities ORDER BY x")
        for text in ['0', '0.000', '1', '2', '4.2', '0.000000001', '1e80', '1e-100', '1e-2001',
                     '2.5e-2001', '2.4999999e-2001', '9.999999999999999999999999', 'inf', 'NaN']:
            check(f"SELECT sqrt('{text}'::numeric)")
        check("SELECT sqrt('-inf'::numeric)", '2201F')
        check("SELECT sqrt(-1.2)", '2201F')
        check("SELECT sqrt(NULL::numeric), sqrt(2::float8)")
        for a in ['0', '0.00', '0.0015', '-0.005', '9.99', '-9.500', '999.995', '5e-1000',
                  '1e300', '-150', '150', 'NaN', '-Infinity', 'Infinity']:
            x = f"'{a}'::numeric"
            check(f"SELECT round({x}), trunc({x}), ceil({x}), ceiling({x}), floor({x}), sign({x}), "
                  f"scale({x}), min_scale({x}), trim_scale({x}), numeric_inc({x})")
            for scale in (-3, -2, 0, 1, 2, 12):
                check(f"SELECT round({x},{scale}), trunc({x},{scale})")
        for a, b in product(['0', '1.0', '-4.2', 'NaN', '-Infinity', 'Infinity'], repeat=2):
            x, y = f"'{a}'::numeric", f"'{b}'::numeric"
            if b == '0' and a != 'NaN':
                for expr in [f'{x}/{y}', f'{x}%{y}', f'div({x},{y})', f'mod({x},{y})']:
                    check('SELECT ' + expr, '22012')
            else:
                check(f'SELECT {x}/{y}, {x}%{y}, div({x},{y}), mod({x},{y})')
        rng = random.Random(354)
        for _ in range(128):
            x, y = [f"'{rng.randrange(-10**80,10**80)}e{rng.randrange(-200,50)}'::numeric"
                    for _ in range(2)]
            check(f"SELECT {x}/{y}, {x}%{y}, div({x},{y})")
        for value, fmt in product([b'1.002', b'0', b'-15', b'Infinity', None], [0, 1]):
            sql = 'SELECT round($1::numeric / 3.0, 8)'
            results.append((value, fmt, _conversation(client, sql, 1700, value, 0, fmt)))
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
        print(len(actual), 'decimal arithmetic checks matched PostgreSQL')
