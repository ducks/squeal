"""Compare the pinned dbsize.sql and additional unit boundaries to PostgreSQL."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/dbsize.sql'
    sql = re.sub(r'--[^\n]*', '', source.read_text())
    cases = [s.strip() for s in sql.split(';') if s.strip()]
    assert len(cases) == 25
    yield from cases
    for unit in range(1, 6):
        factor = 1024 ** unit
        for midpoint in (10, 10239):
            edge = (midpoint * 2 + 1) * factor // 2
            for value in (f'{edge - 1}.999999999999999999999', f'{edge}.00'):
                yield f'SELECT pg_size_pretty({value}::numeric), pg_size_pretty(-{value}::numeric)'
    yield "SELECT pg_size_pretty('1e90'::numeric), pg_size_pretty(0::numeric(5,2))"
    yield 'SELECT pg_size_pretty(NULL::numeric), pg_size_pretty(NULL::int8), pg_size_bytes(NULL)'
    yield "SELECT pg_catalog.pg_size_pretty(pg_catalog.pg_size_bytes('20MB'::varchar))"
    yield "SELECT pg_size_bytes('30'::char(10)), pg_size_bytes('1TB'::name)"
    for value in ['.5', '-.5', '0.00048828125kB', '1E+2 kb', '1e', '1e+', '1 k', '1KiB',
                  '9223372036854775807.49', '-8192 PB', '8192 PB', '-9223372036854775808.5']:
        yield f"SELECT pg_size_bytes('{value}')"
    yield 'SELECT -9223372036854775808, -9223372036854775809, 9223372036854775808'
    yield 'SELECT 9223372036854775808::int8'
    yield 'SELECT pg_size_pretty(NULL)'
    yield 'SELECT pg_size_pretty(1)'
    yield 'SELECT pg_size_pretty(true)'
    yield 'SELECT pg_size_bytes(1)'
    yield 'SELECT pg_size_pretty()'
    yield 'SELECT 2288::regproc, 3166::regproc, 3334::regproc'


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        # Decimal literals use the PostgreSQL numeric range, including the
        # former Squeal cutoff. Check the decoded result without logging it.
        for width in (4097, 131072, 131073):
            literal = '9' * width
            events = query(client, 'SELECT ' + literal)
            if width <= 131072:
                assert error_code(events) is None and rows(events) == [[literal]], width
            else:
                assert error_code(events) == '22003', (width, error_code(events))
        for sql in statements():
            events = query(client, sql)
            errors = [tuple(e['fields'].get(k) for k in 'CMDH') for e in events if e['tag'] == 'E']
            fields = [(col['name'], col['oid'], col['length'], col['modifier'])
                      for e in events if e['tag'] == 'T' for col in e['columns']]
            records.append((sql, fields if not errors else [], rows(events), errors))
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-dbsize-') as temp:
        base = Path(temp)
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
        differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(expected), 'size function comparisons matched PostgreSQL')


if __name__ == '__main__':
    main()
