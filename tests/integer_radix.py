"""Compare signed integer widths for PostgreSQL radix functions."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    cases = [line for line in source.read_text().splitlines()
             if line.startswith(('select to_hex(', 'select to_oct(', 'select to_bin('))]
    assert len(cases) == 12
    yield from cases
    for width in (16, 32, 64):
        limit = 1 << (width - 1)
        for value in ('NULL', -limit, -1, 0, 1, limit - 1):
            arg = f'({value})::int{width // 8}'
            yield f'SELECT to_bin({arg}), to_oct({arg}), to_hex({arg})'
    yield 'SELECT to_hex(NULL)'


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='integer-radix-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert [r[-1][0][0] for r in expected if r[-1]] == ['42725'] * 7
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        differences = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'integer radix checks matched PostgreSQL')
