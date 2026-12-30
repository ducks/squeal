"""SQL OVERLAY on UTF-8 characters, bytes, and bits."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    cases = [line for line in source.read_text().splitlines()
             if line.startswith('SELECT ') and 'overlay(' in line.lower()]
    assert len(cases) == 7
    yield from cases
    yield "SELECT encode(decode('00015c7f80ff','hex'), 'EsCaPe')"
    for source, insert in [("'é🚀abc'", "'文ç'"), ("'abc'::bytea", "'xy'::bytea"),
                           ("B'1001'", "B'01'")]:
        for placement in ['2', '8', '2 FOR -5', '3 FOR 0', 'NULL', '0', '2147483647']:
            yield f'SELECT overlay({source} placing {insert} from {placement})'


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='string-overlay-') as tmp:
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

        assert len([r for r in expected if r[-1]]) == 6
        differences = [(a, b) for a, b in zip(expected, actual, strict=True)
                       if result(a) != result(b)]
        assert not differences, differences
        print(len(actual), 'overlay checks matched PostgreSQL')
