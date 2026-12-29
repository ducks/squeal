"""Check numeric exp output, scales, wire encoding and errors against PostgreSQL."""
from contextlib import closing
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
                value = (code, fields['M'], events[-1]['status'])
            else:
                value = frames(events)
            results.append((sql, value))

        for value in ['0.0', '1.0', '1.0::numeric(71,70)', '-1.0', '0.01', '0.03125',
                      '32.999', '-32.999', '123.456', '-123.456', '1234.5678',
                      '5999.999', '-5999.999', '-6000.0', '-10000.0', '1e-1100',
                      '2.302585092994045', '-2.302585092994045',
                      '1::numeric(1000,999)', '2.302585092994045684017991454684364',
                      '5', '0.0::float4', '-5.0::float8', "'1'", 'NULL::numeric']:
            check(f"SELECT exp({value})")
        for value in ['NaN', 'Infinity', '-Infinity', '1e-2000', '-1e900']:
            check(f"SELECT exp('{value}'::numeric)")
        for value in ['6000', '7000.00', '1e400', '5999.99999999999999999']:
            check(f"SELECT exp('{value}'::numeric)", '22003')
        for value in [-5000, -10000]:
            check(f"SELECT coalesce(nullif(exp({value}::numeric), 0), 0)")
        rng = Random(358)
        for _ in range(150):
            mantissa = rng.randrange(-10**15, 10**15)
            scale = rng.randrange(13, 55)
            check(f"SELECT exp({mantissa}e-{scale})")
        for fmt in (0, 1):
            for value in (b'0.12345', b'-123.456', b'1234.5678', b'-Infinity'):
                results.append(((value, fmt), _conversation(client, 'SELECT exp($1)', 1700, value, 0, fmt)))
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
        print(len(actual), 'exponential checks matched PostgreSQL')
