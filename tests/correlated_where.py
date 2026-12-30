"""Scalar predicates that reference an outer row through their WHERE clause."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield 'CREATE TABLE hits (id int, enabled bool)'
    yield 'CREATE TABLE flags (k int, active bool)'
    yield 'INSERT INTO hits VALUES (1,true),(2,false),(3,NULL),(4,true),(NULL,false)'
    yield 'INSERT INTO flags VALUES (1,true),(2,false),(3,NULL),(NULL,true)'
    scalar = '(SELECT f.active FROM flags f WHERE f.k=h.id)'
    for condition in [scalar, f'NOT {scalar}', f'{scalar} IS NULL',
                      f'h.enabled OR {scalar}', f'{scalar}=h.enabled',
                      f'COALESCE({scalar},true)', f'{scalar} OR NOT {scalar}',
                      '(SELECT h.active FROM flags h WHERE h.k=1)']:
        yield f'SELECT h.id FROM hits h WHERE {condition} ORDER BY h.id'
    yield f'SELECT h.id FROM hits h LEFT JOIN flags b ON b.k=h.id WHERE b.k IS NULL OR {scalar} ORDER BY h.id'
    yield """SELECT t.typname FROM pg_catalog.pg_type t
        WHERE (t.typrelid = 0 OR (SELECT c.relkind = 'c' FROM pg_catalog.pg_class c WHERE c.oid = t.typrelid))
        AND t.typname IN ('int4','bool') ORDER BY 1"""
    yield 'INSERT INTO flags VALUES(1,false)'
    yield f'SELECT h.id FROM hits h WHERE {scalar}'


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='correlated-where-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert [r[-1][0][0] for r in expected if r[-1]] == ['21000']
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        differences = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'correlated filter checks matched PostgreSQL')
