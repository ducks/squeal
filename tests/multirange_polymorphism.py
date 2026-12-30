"""Check multirange type inference and routine persistence against PostgreSQL."""
from pathlib import Path
import re
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
    sql = source.read_text()
    for start, end, count in [
        ('-- Test polymorphic type system', '-- Arrays of multiranges', 22),
        ('-- OUT/INOUT/TABLE functions', '-- Check that numeric overflow', 17),
    ]:
        block = sql.split(start)[1].split(end)[0]
        selected = re.findall(r'^(?:create function|select|drop function).*?;(?= *(?:--|$))', block, re.M | re.S)
        assert len(selected) == count, len(selected)
        yield from selected
    yield "SELECT range_add_bounds(multirange(int8range(5,13)))"
    yield "SELECT range_add_bounds('{}'::nummultirange), multirange(NULL::numrange)"
    yield "SELECT range_merge('{(,4),[7,)}'::int4multirange), range_merge('{}'::int4multirange)"
    yield "SELECT range_merge('{[1,4),[8,14)}'::int4multirange), range_merge(NULL::int4multirange)"
    yield "SELECT range_add_bounds(true)"
    yield "SELECT range_add_bounds(NULL)"
    yield 'CREATE TYPE letters AS RANGE (subtype=text, collation="C")'
    yield "SELECT mr_polymorphic('[a,b)'::letters)::text"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-multirange-poly-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        restart = ["SELECT range_add_bounds(nummultirange(numrange(1.1,3.4)))",
                   "SELECT * FROM mr_outparam_succeed3(int4multirange(int4range(1,5)))",
                   "SELECT mr_polymorphic('[a,d)'::letters)::text"]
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
        for expected_row, actual_row in differences:
            print(expected_row, actual_row)
        assert not differences, len(differences)
        print(len(actual), 'multirange polymorphism observations matched PostgreSQL')
