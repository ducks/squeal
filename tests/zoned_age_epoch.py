"""Compare zoned age and Unix conversion with the pinned PostgreSQL server."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    cases = [line.split(';')[0] for line in source.read_text().splitlines()
             if line.startswith(('SELECT to_timestamp(', 'SELECT age('))]
    assert len(cases) == 13
    yield 'SET TIME ZONE \'UTC\''
    yield from cases
    for value in ('NULL', '-210866803201', '9224318016000', '-0.125', '946684800.0000005'):
        yield f'SELECT to_timestamp({value})'
    yield "SET TIME ZONE 'America/New_York'"
    yield 'SELECT age(current_date::timestamptz), age(NULL::timestamptz)'
    for a, b in [('2024-03-10 12:00', '2024-03-09 12:00'),
                 ('2024-11-03 01:15-05', '2024-11-03 01:45-04'),
                 ('2024-03-01 00:00', '2024-02-29 23:59:59.99')]:
        for x, y in [(a, b), (b, a)]:
            yield f"SELECT age(timestamptz '{x}', timestamptz '{y}')"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='zoned-age-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        # PostgreSQL can reject constants before sending RowDescription.
        def result(row):
            sql, fields, rows, tags, errors = row
            return sql, None if errors else fields, rows, tags, errors

        assert len([r for r in expected if r[-1]]) == 5
        differences = [(a, b) for a, b in zip(expected, actual, strict=True)
                       if result(a) != result(b)]
        assert not differences, differences
        print(len(actual), 'zoned age and epoch checks matched PostgreSQL')
