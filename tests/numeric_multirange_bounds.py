"""Compare numeric range expansion, ANALYZE and recovery with PostgreSQL."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
    block = source.read_text().split('-- Check that numeric overflow during analyze')[1]
    selected = [s for s in block.splitlines() if s.endswith(';')]
    assert len(selected) == 4
    yield from selected
    yield 'CREATE TABLE wide_bounds (id int, r nummultirange)'
    yield """INSERT INTO wide_bounds VALUES
        (1, '{[1e1000,2e1000],[-9e131071,9e131071]}'),
        (2, '{[0.0001,1e70000)}'),
        (3, nummultirange(numrange(-1e131071,1e131071)))"""
    yield 'ANALYZE wide_bounds'
    yield "SELECT '{[1e131072,)}'::nummultirange"


def check(port, queries):
    return list(observe(port, queries))


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='numeric-multirange-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        reads = ['SELECT id,r FROM wide_bounds ORDER BY id',
                 'SELECT id,r::text::nummultirange FROM wide_bounds ORDER BY id',
                 'SELECT range_merge(r) FROM wide_bounds ORDER BY id']
        pg = reference(base)
        try:
            expected = check(pg.port, queries + reads + reads)
            assert [row[-1][0][0] for row in expected if row[-1]] == ['22003']
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for batch in [queries + reads, reads]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(check(server.port, batch))
                    excessive = ','.join(['[1e131071,2e131071]'] * 40)
                    row, = check(server.port, [f"SELECT '{{{excessive}}}'::nummultirange"])
                    assert row[-1][0][0] == '54000'
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (str(left)[:400], str(right)[:400])
            print(layout, len(actual), 'wide bound checks matched PostgreSQL')
