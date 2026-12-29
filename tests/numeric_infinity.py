"""Check exact numeric infinity semantics against PostgreSQL 18.7."""
from contextlib import closing
from itertools import product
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
            assert error_code(events) == code, (sql, events)
            if code:
                fields = next(e['fields'] for e in events if e['tag'] == 'E')
                value = (code, fields['M'], fields.get('D'), events[-1]['status'])
            else:
                value = frames(events)
            results.append((sql, value))

        for text in ['+inF', ' -Infinity ', 'nan']:
            x = f"'{text}'::numeric"
            check(f"SELECT {x}, -{x}, abs({x}), {x}::text, {x} / (-2)")
            check(f"SELECT hash_numeric({x}), hash_numeric_extended({x}, 92)")
            check(f"SELECT '1/2'::pg_lsn + {x}", "0A000")
            check(f"SELECT {x}::float4, {x}::float8, '{text}'::float4::numeric, "
                  f"'{text}'::float8::numeric")
            check(f"SELECT {x} / 0", None if text == 'nan' else '22012')
            for target in ['int2', 'int4', 'int8']:
                check(f"SELECT {x}::{target}", '0A000')
            for fmt in [0, 1]:
                response = _conversation(client, 'SELECT $1::numeric', 1700, text.encode(), 0, fmt)
                results.append(((text, fmt), response))
            if text != 'nan':
                check(f"SELECT {x}::numeric(3,-2)", '22003')
                check(f"SELECT width_bucket({x},0,1,4), width_bucket({x},1,0,4)")
                check(f"SELECT width_bucket(0,{x},1,4)", '2201G')

        for a, b in product(['-inf', '-2.5', '0', '1.0', 'inf', 'nan'], repeat=2):
            x, y = f"'{a}'::numeric", f"'{b}'::numeric"
            check(f'SELECT {x} + {y}, {x} - {y}, {x} * {y}, {x} < {y}, {x} = {y}')
        for a, b in product(['-inf', 'inf', 'nan'], ['-inf', '-3', '0', '2', '3', '4.5', 'inf', 'nan']):
            check(f"SELECT power('{a}'::numeric, '{b}'), '{a}'::numeric ^ '{b}'",
                  '2201F' if a == '-inf' and b == '4.5' else None)
        for a, b in product(['0', '1', '-1', '0.5', '-4.2'], ['-inf', 'inf', 'nan']):
            check(f"SELECT power('{a}'::numeric, '{b}')",
                  '2201F' if a == '0' and b == '-inf' else None)
        for value in ['+ infinity', 'InfX', '++inf', '-NaN']:
            check(f"SELECT '{value}'::numeric", '22P02')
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
        print(len(actual), 'numeric infinity checks matched PostgreSQL')
