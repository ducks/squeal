"""Correlated EXISTS with computed outer keys and catalog identities."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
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
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql'
    lines = source.read_text().splitlines()
    # Probe registered input, output, modifier and shell procedures. Other
    # pseudo-type descriptors remain outside the pg_type inventory.
    yield """SELECT p1.oid, p1.proname FROM pg_proc AS p1
        WHERE p1.oid IN (43, 2292, 2293, 2399, 2500, 2914)
          AND p1.prorettype = 'cstring'::regtype
          AND NOT EXISTS(SELECT 1 FROM pg_type WHERE typoutput = p1.oid)
          AND NOT EXISTS(SELECT 1 FROM pg_type WHERE typmodout = p1.oid)
          AND p1.oid != 'shell_out(void)'::regprocedure ORDER BY 1"""
    yield '\n'.join(lines[860:864])
    yield """SELECT p.oid FROM pg_proc p WHERE p.oid IN (2147, 65, 42)
        AND EXISTS (SELECT 1 FROM pg_aggregate a WHERE a.aggfnoid = p.oid) ORDER BY 1"""
    yield """SELECT t.oid FROM pg_type t WHERE t.oid IN (23, 25)
        AND EXISTS (SELECT 1 FROM pg_proc p WHERE t.typinput = p.oid) ORDER BY 1"""
    for alias, oid in [('regproc', 42), ('regclass', 1259), ('regnamespace', 11),
                       ('regtype', 23), ('regprocedure', 65), ('regoperator', 96)]:
        value = f'{oid}::oid'
        key = f'{value}::{alias}'
        yield f'SELECT {value} IN (SELECT {key}), {key} IN (SELECT {value}), {key} IN (SELECT {key})'
        yield f'SELECT 0::oid NOT IN (SELECT {key}), NULL::oid IN (SELECT {key})'
        yield f'SELECT {value} NOT IN (SELECT NULL::{alias}), NULL::{alias} IN (SELECT {value} WHERE false)'
    yield "SELECT 'int4in'::regproc IN (SELECT typinput FROM pg_type WHERE oid = 23)"
    yield "SELECT 'shell_out(void)'::regprocedure, 'pg_catalog.cstring_recv(internal)'::regprocedure::oid"
    yield "SELECT '42' IN (SELECT 42::oid::regproc)"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='correlated-exists-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert not any(r[-1] for r in expected), [r for r in expected if r[-1]]
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        differences = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'EXISTS and membership checks matched PostgreSQL')
