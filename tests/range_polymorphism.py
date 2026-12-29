"""Compare range-polymorphic SQL function calls and diagnostics."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
    block = source.read_text().split('-- Test polymorphic type system')[1].split('-- Arrays of ranges')[0]
    selected = re.findall(r'^(?:create function|select|drop function).*?;(?= *(?:--|$))', block, re.M | re.S)
    assert len(selected) == 18, selected
    yield from selected
    yield "SELECT range_add_bounds(int8range(2,12))"
    yield "SELECT range_add_bounds('empty'::numrange), range_add_bounds(NULL::int4range)"
    yield "SELECT range_add_bounds(3)"
    yield "CREATE FUNCTION keep_range(anyrange) RETURNS anyrange LANGUAGE sql AS 'SELECT $1'"
    yield "SELECT keep_range(int4range(2,9)), keep_range(numrange(1.00,9.75))"
    yield "CREATE FUNCTION promote(a anycompatiblearray, r anycompatiblerange) RETURNS anycompatiblearray LANGUAGE sql AS 'SELECT a'"
    yield "SELECT promote(ARRAY[5,NULL], numrange(1,2)), promote(ARRAY[4], int8range(0,7))"
    yield "SELECT promote(ARRAY['a'], numrange(1,2))"
    yield "CREATE FUNCTION plain_arg(anycompatible, anycompatiblerange) RETURNS anycompatible LANGUAGE sql AS 'SELECT $1 + upper($2)'"
    yield "SELECT plain_arg(8, numrange(1,2.5))"
    yield "SELECT plain_arg(1.2, int4range(1,10))"
    yield "CREATE FUNCTION bad_output(anyarray) RETURNS anycompatible LANGUAGE sql AS 'SELECT $1[1]'"
    yield "CREATE FUNCTION mixed(anyrange, anycompatiblearray) RETURNS anyelement LANGUAGE sql AS 'SELECT lower($1)'"
    yield "SELECT mixed(numrange(1.5,7), ARRAY['abc'])"
    yield "SELECT rangetypes_sql(NULL::numrange, ARRAY[2.0])"
    yield "SELECT keep_range(NULL)"
    yield "SELECT plain_arg(8, NULL)"
    yield "SELECT rangetypes_sql(int4range(4,10), '{5,9}')"
    yield "SELECT rangetypes_sql(int4range(4,10), ARRAY[4.5])"
    yield "CREATE FUNCTION use_pair(anyrange,anyrange) RETURNS anyrange LANGUAGE sql AS 'SELECT $1'"
    yield "SELECT use_pair(int4range(1,2), numrange(3,4))"
    yield "SELECT use_pair(int4range(4,8), '[1,3)')"
    yield "CREATE FUNCTION plain_arg(integer, int4range) RETURNS integer LANGUAGE sql AS 'SELECT $1 - upper($2)'"
    yield "SELECT plain_arg(8,int4range(1,4)), plain_arg(8,numrange(1,4))"
    yield "CREATE FUNCTION raw_value(anycompatible) RETURNS anycompatible LANGUAGE sql AS 'SELECT $1'"
    yield "SELECT raw_value('unknown')"
    yield "DROP FUNCTION keep_range(anyrange)"


def observe(port, statements):
    with closing(NamedClient(port)) as client:
        for sql in statements:
            events = query(client, sql)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(key) for key in 'CMDHP') for e in events if e['tag'] == 'E']
            tags = [e for e in events if e['tag'] == 'C']
            yield sql, fields, rows(events), tags, errors


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-polymorphic-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        restart = ["SELECT rangetypes_sql(int4range(2,4),ARRAY[3])",
                   "SELECT plain_arg(17, numrange(1,2.25))"]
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
        print(len(actual), 'range polymorphism observations matched PostgreSQL')
