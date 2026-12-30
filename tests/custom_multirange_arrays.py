"""Compare user-defined multirange arrays on both sides of recovery."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import Server
from transaction_timeout_reference import reference


def statements(restart):
    if not restart:
        yield 'CREATE TYPE letter_span AS RANGE (subtype=text, collation="C", multirange_type_name=letters)'
        yield 'CREATE TYPE score_range AS RANGE (subtype=int4)'
        yield 'CREATE TYPE float8range AS RANGE (subtype=float8, subtype_diff=float8mi)'
        yield 'CREATE TYPE textrange AS RANGE (subtype=text, collation="C")'
        yield 'CREATE TABLE spans (id int, a letters[], b score_multirange[])'
        yield """INSERT INTO spans VALUES (1, ARRAY[letters(letter_span('a','z')),NULL],
            ARRAY[score_multirange(score_range(1,5)),score_multirange()])"""
        yield """INSERT INTO spans VALUES (2, '{"{[a,d),[g,j)}","{}"}', '{NULL,"{[8,9)}"}')"""
    yield 'SELECT id,a::text,b::text FROM spans ORDER BY id'
    yield 'SELECT id,lower(a[1]),upper(b[1]) FROM spans ORDER BY id'
    yield 'SELECT array_length(a,1), b[2] IS NULL FROM spans ORDER BY id'
    yield 'SELECT a::text::letters[]::text FROM spans ORDER BY id'
    yield """SELECT a.typname, b.typname, format_type(a.oid,NULL) FROM pg_type a
        JOIN pg_type b ON b.oid=a.typelem WHERE a.typname IN ('_letters','_score_multirange')
        ORDER BY a.typname"""
    yield """SELECT t.typname, a.typname, a.typelem=t.oid, a.typalign,
                    a.typsubscript, format_type(a.oid,NULL)
             FROM pg_type t JOIN pg_type a ON t.typarray=a.oid
             WHERE t.typname IN ('float8range','textrange','score_range','letter_span',
                                 'float8multirange','textmultirange','score_multirange','letters')
             ORDER BY t.typname"""
    yield "SELECT 'textrange[]'::regtype,'_float8range'::regtype"
    if restart:
        yield 'DROP TYPE float8range'
        yield 'DROP TYPE textrange'
        yield 'DROP TABLE spans'
        yield 'DROP TYPE letter_span'
        yield 'DROP TYPE score_range'


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='custom-multirange-arrays-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = list(observe(pg.port, [*statements(False), *statements(True)]))
            assert all(not r[-1] for r in expected), [r for r in expected if r[-1]]
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in (False, True):
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, statements(restart)))
                    if not restart:
                        result, = observe(server.port, ['DROP TYPE letter_span'])
                        assert result[-1][0][0] == '2BP01', result
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'custom multirange array checks matched PostgreSQL')
