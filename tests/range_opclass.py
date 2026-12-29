"""Compare text pattern range scans, operators and difference function diagnostics."""
from pathlib import Path
import re
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
    text = source.read_text()
    yield re.search(r'^create type bogus_float8range .*?;', text, re.M).group()
    block = text.split('-- test a custom range type with a non-default operator class')[1]
    selected = re.findall(r'^(?:create|insert|explain|select|drop)\b[^;]*;', block, re.M)
    assert len(selected) == 7
    yield from selected
    yield 'CREATE TYPE bad AS RANGE (subtype=float8, subtype_diff=unknown_diff)'
    yield 'CREATE TYPE bad AS RANGE (subtype=int, subtype_diff=int4mi)'
    yield 'CREATE TYPE bad AS RANGE (subtype=float8, subtype_diff=pg_catalog.float8eq)'
    yield 'CREATE FUNCTION wrong(a int,b int) RETURNS int LANGUAGE sql AS $$ SELECT a+b $$'
    yield 'CREATE TYPE bad AS RANGE (subtype=int, subtype_diff=wrong)'
    yield 'CREATE FUNCTION unstable(a int,b int) RETURNS float8 LANGUAGE sql AS $$ SELECT 1::float8 $$'
    yield 'CREATE TYPE bad AS RANGE (subtype=int, subtype_diff=unstable)'
    yield 'CREATE TYPE bad AS RANGE (subtype=int, subtype_opclass=text_pattern_ops)'
    yield 'CREATE TYPE letters AS RANGE (subtype=text, subtype_opclass=pg_catalog.text_pattern_ops, collation="C")'
    yield 'CREATE TYPE letters_default AS RANGE (subtype=text, subtype_opclass=text_pattern_ops)'
    yield 'CREATE TABLE words(w text COLLATE "C")'
    yield "INSERT INTO words VALUES ('a'),('é'),('b'),('c'),('cb'),('Z'),('a''b'),(NULL)"
    yield 'CREATE TEMP TABLE temp_words(w text)'
    yield "INSERT INTO temp_words VALUES ('A'),('B'),(NULL)"
    yield 'BEGIN'
    yield 'CREATE TYPE rolled_back AS RANGE (subtype=text,subtype_opclass=text_pattern_ops)'
    yield "SELECT * FROM temp_words WHERE w <@ rolled_back('A','C')"
    yield 'ROLLBACK'
    yield 'CREATE TYPE rolled_back AS RANGE (subtype=text,subtype_opclass=text_pattern_ops)'
    yield "SELECT * FROM temp_words WHERE w <@ rolled_back('A','B')"
    yield 'DROP TYPE rolled_back'
    yield from scans()


def scans():
    yield ("SELECT t.typname, r.rngsubtype,r.rngcollation,r.rngsubopc FROM pg_type t JOIN pg_range r "
           "ON r.rngtypid=t.oid WHERE t.typname IN ('letters','letters_default') ORDER BY t.typname")
    for condition in [
        "w <@ letters('a','c','(]')",
        "letters_default('a','é') @> w",
        "w <@ letters('a''b',NULL)",
        "w <@ letters(NULL,'b')",
    ]:
        stmt = 'SELECT * FROM words WHERE ' + condition
        yield 'EXPLAIN (COSTS OFF) ' + stmt
        yield stmt
    yield "SELECT * FROM words WHERE w <@ letters(NULL,NULL)"
    yield "SELECT * FROM words WHERE w <@ 'empty'::letters"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-opclass-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        restart = list(scans())
        pg = reference(base)
        try:
            expected = list(observe(pg.port, queries + restart))
        finally:
            pg.kill()
        actual = []
        for batch in [queries, restart]:
            server = Server(base / 'native', base)
            try:
                actual.extend(observe(server.port, batch))
            finally:
                server.kill()
        differences = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not differences, differences
        print(len(actual), 'range operator class observations matched PostgreSQL')
