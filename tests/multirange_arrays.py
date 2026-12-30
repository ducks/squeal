"""Compare multirange arrays and their recovered contents with PostgreSQL."""
from pathlib import Path
import tempfile

from range_polymorphism import observe as compare
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    queries = []
    if not restart:
        source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
        block = source.read_text().split('-- Arrays of multiranges')[1].split('-- Multiranges of arrays')[0]
        queries = [s for s in block.splitlines() if s.endswith(';')]
        assert len(queries) == 5
        queries.extend([
            'CREATE TABLE buckets (id int, i int4multirange[], b int8multirange[], n nummultirange[])',
            """INSERT INTO buckets VALUES (1, ARRAY['{[1,4),[4,9)}'::int4multirange,NULL],
            ARRAY['{(,3),[4294967296,)}'::int8multirange,'{}'],
            ARRAY['{[1.25,2.50],(3.0,6)}'::nummultirange])""",
            """INSERT INTO buckets VALUES (2, '{}', '{"{[2,5)}",NULL}', '{NULL,"{}"}')""",
            "CREATE TABLE merged AS SELECT range_agg(int8range(1,2)) FROM buckets",
        ])
    queries.extend([
        "SELECT * FROM merged",
        'SELECT * FROM buckets ORDER BY id',
        'SELECT i[1], b[1], n[1] FROM buckets ORDER BY id',
        'SELECT i::text, b::text, n::text FROM buckets ORDER BY id',
        'SELECT array_length(b,1), b[2] IS NULL FROM buckets ORDER BY id',
        'SELECT ARRAY[ARRAY[int8multirange(int8range(3,8))],ARRAY[int8multirange()]]',
    ])
    return list(compare(port, queries))


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='multirange-arrays-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
            assert all(not row[-1] for row in expected), expected
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in [False, True]:
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            mismatches = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not mismatches, mismatches
            print(layout, len(actual), 'multirange array observations matched PostgreSQL')
