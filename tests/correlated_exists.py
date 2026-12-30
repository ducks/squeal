"""Correlated EXISTS with computed outer keys."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE labels (label text, id int)"
    yield "CREATE TABLE markers (tag name, k int)"
    yield "INSERT INTO labels VALUES ('a',1),('b',2),('c',3),(NULL,4)"
    yield "INSERT INTO markers VALUES ('_a',1),('_b',3),('_b',3),(NULL,4)"
    for predicate in [
        "m.tag = ('_' || l.label)::name",
        "('_' || l.label)::name = m.tag AND m.k = l.id",
        "m.tag = ('_' || label)::name",
        "m.tag = ('_' || l.label)::name AND m.k = 3",
        "m.tag = ('_' || 'a')::name",
    ]:
        for negate in ['', 'NOT']:
            yield f"""SELECT l.id FROM labels l WHERE {negate} EXISTS
                (SELECT 1 FROM markers m WHERE {predicate}) ORDER BY 1"""
    yield """SELECT l.id FROM labels l WHERE EXISTS
        (SELECT 1 FROM labels l WHERE l.label = ('_' || l.label)::text) ORDER BY 1"""


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='correlated-exists-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert [r[-1][0][0] for r in expected if r[-1]] == []
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        differences = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'EXISTS expression checks matched PostgreSQL')
