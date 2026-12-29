"""Compare one-row polymorphic SQL function outputs with PostgreSQL."""
from pathlib import Path
import re
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
    block = source.read_text().split('-- OUT/INOUT/TABLE functions')[1].split('-- Test support functions')[0]
    selected = re.findall(r'^(?:create function|select).*?;(?= *(?:--|$))', block, re.M | re.S)
    assert len(selected) == 13, selected
    yield from selected
    yield "SELECT * FROM outparam2_succeed(numrange(1.01,20.22))"
    yield "SELECT * FROM outparam_succeed(NULL::int4range)"
    yield "SELECT * FROM inoutparam_succeed(int8range(1,7))"
    yield "SELECT u,l FROM table_succeed(numrange(1.25,9.25)) WHERE l < 5"
    yield "SELECT t.x, t.y FROM table_succeed(int4range(1,8)) AS t(x,y)"
    yield "SELECT * FROM table_succeed('empty'::int4range)"
    yield "CREATE FUNCTION mixed_out(a integer, OUT a1 integer, INOUT b integer) LANGUAGE sql AS 'SELECT $2,$1'"
    yield "SELECT * FROM mixed_out(2,5)"
    yield "SELECT mixed_out(3,10)"
    yield "CREATE FUNCTION fixed_out() RETURNS TABLE(x integer,y text) LANGUAGE sql AS $$ SELECT 1,'foo'::text $$"
    yield "SELECT * FROM fixed_out()"
    yield "CREATE FUNCTION single_out(a anyrange, OUT b anyelement) LANGUAGE sql AS 'SELECT lower(a)'"
    yield "SELECT * FROM single_out(numrange(1.125,8))"
    yield "CREATE FUNCTION pair_compatible(a anycompatiblearray, r anycompatiblerange, OUT lo anycompatible, OUT hi anycompatiblearray) LANGUAGE sql AS 'SELECT lower(r), a'"
    yield "SELECT * FROM pair_compatible(ARRAY[2,3],numrange(1,9))"
    yield "CREATE FUNCTION strict_pair(a anyrange) RETURNS TABLE(lo anyelement, hi anyelement) LANGUAGE sql STRICT AS 'SELECT lower(a),upper(a)'"
    yield "SELECT * FROM strict_pair(NULL::int4range)"
    yield "CREATE FUNCTION single_table(a anyrange) RETURNS TABLE(b anyelement) LANGUAGE sql STRICT AS 'SELECT lower(a)'"
    yield "SELECT * FROM single_table(NULL::int4range)"
    yield "SELECT * FROM single_table('empty'::int4range)"
    yield "SELECT * FROM single_table(numrange(2,8))"
    yield "SELECT x,l,u FROM generate_series(1,3) g(x), table_succeed(int4range(x,x+2)) ORDER BY x"
    yield "DROP FUNCTION mixed_out(integer,integer)"
    yield "CREATE FUNCTION trange(x int, OUT y int) LANGUAGE SQL AS $$SELECT $1$$"
    yield "SELECT f FROM trange(1) AS f"
    yield "SELECT f, f.y FROM trange(5) f WHERE f = 5"
    yield "SELECT f FROM trange(5) AS f(z)"
    yield "SELECT f FROM single_out(int4range(3,9)) AS f"
    yield "CREATE TABLE single_column (i int)"
    yield "INSERT INTO single_column VALUES (1)"
    yield "SELECT a::text FROM single_column a"
    yield "CREATE DOMAIN small_range AS int4range CHECK (upper(value)<5)"
    yield "CREATE FUNCTION uf(a anyrange) RETURNS anyelement LANGUAGE SQL AS $$SELECT upper(a)$$"
    yield "SELECT uf('[1,3)'::small_range)"
    yield "SELECT uf('[1,6)'::small_range)"
    yield "SELECT uf(NULL::small_range)"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-outputs-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        restart = ["SELECT * FROM inoutparam_succeed(numrange(1.25,8.75))",
                   "SELECT * FROM table_succeed(int4range(4,17))"]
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
        print(len(actual), 'range output observations matched PostgreSQL')
