"""Typed component expansion, normalization and outside bounds against live PG."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            if code:
                results.append((sql, code))
            elif 'textrange' in sql and 'unnest' in sql:
                fields = next(e['columns'] for e in events if e['tag'] == 'T')
                assert fields[0]['oid'] == text_oid
                results.append((sql, fields[0]['name'], rows(events)))
            else:
                results.append((sql, frames(events)))

        check('CREATE TYPE textrange AS RANGE (subtype=text,collation="C")')
        text_oid = int(rows(query(client, "SELECT oid FROM pg_type WHERE typname='textrange'"))[0][0])
        path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
        source = path.read_text()
        block = source.split('-- test unnest(multirange) function')[1].split('-- create some test data')[0]
        targets = [line for line in block.splitlines() if line.startswith('select ')]
        assert len(targets) == 3
        for sql in targets:
            check(sql)
        check("SELECT unnest(NULL::int4multirange)")
        check("SELECT unnest('{}'::int8multirange)")
        check("SELECT unnest(ARRAY[2,NULL,1]) AS item")
        check("SELECT pg_catalog.unnest('{[6,9),[1,3),[3,5)}'::int4multirange) AS part ORDER BY part DESC")
        check("SELECT r, lower(r), upper(r) FROM unnest('{(,2),[5,)}'::nummultirange) t(r)")
        check("SELECT * FROM unnest('{empty, [1,2),[2,4)}'::int4multirange)")
        check("SELECT * FROM unnest(NULL::nummultirange) AS n")
        check("SELECT i,r FROM generate_series(1,3) i, LATERAL "
              "unnest(nummultirange(numrange(i,i+1),numrange(i+2,i+3))) t(r) ORDER BY i,r")
        check("SELECT unnest(1)", "42883")
        check("SELECT unnest('[1,2)'::int4range)", "42883")
        check("SELECT nummultirange(int4range(1,2))", "42883")
        check("SELECT nummultirange(variadic ARRAY[NULL::numrange])", "22004")
        check("SELECT int4multirange(variadic ARRAY[NULL::int4range])", "22004")
        check("SELECT nummultirange(variadic NULL::numrange[])")
        check("SELECT nummultirange(variadic ARRAY[numrange(1,2),numrange(2,4)])")
        check("SELECT int4multirange(variadic ARRAY[int4range(1,2),int4range(2,4)])")
        check("SELECT nummultirange(variadic '{}'::numrange[])")
        check("SELECT nummultirange(numrange(2.0, 1.0))", "22000")
        check("SELECT nummultirange(numrange(5.0, 6.0), numrange(1.0, 2.0))")
        check("SELECT unnest(datemultirange(daterange('2000-01-01','2000-01-10','[]')))")
        check("SELECT unnest(tsmultirange(tsrange('2020-01-01','2020-01-02')))")
        check("SELECT unnest(tstzmultirange(tstzrange('2020-01-01','2020-01-02')))")
        check("SELECT unnest(int8multirange(int8range(5,10),int8range(10,15)))")
        for expr in [
                "NULL::nummultirange", "nummultirange()", "'{(,)}'::nummultirange",
                "'{(,5)}'::nummultirange", "'{[3,)}'::nummultirange",
                "nummultirange(numrange(1.7,1.7,'[]'),numrange(1.9,2.1))",
                "'{(1,2],(4,7]}'::nummultirange", "'{[1,3],[6,8]}'::int4multirange",
                "'{(,3],[6,)}'::int4multirange", "int4multirange()",
                "textmultirange(textrange('a','d'),textrange('y','z','[]'))"]:
            check('SELECT ' + ','.join(f'{fn}({expr})' for fn in
                  ['isempty', 'lower', 'upper', 'lower_inc', 'lower_inf', 'upper_inc', 'upper_inf']))
        block = source.split('-- x is contained by mr')[1].split('-- overlaps')[1].split('-- test GiST index')[0]
        operators = [line for line in block.splitlines() if line.lower().startswith('select ')]
        assert len(operators) == 241
        for sql in operators:
            check(sql)
        mr = "'{[1,3),[5,9]}'::nummultirange"
        for action in ['overlaps', 'adjacent', 'before', 'after', 'overleft', 'overright',
                       'contains', 'contained_by']:
            for lhs, rhs in [('range', 'multirange'), ('multirange', 'range'),
                             ('multirange', 'multirange')]:
                def arg(kind):
                    return mr if kind == 'multirange' else 'numrange(3,5)'
                check(f"SELECT {lhs}_{action}_{rhs}({arg(lhs)}, {arg(rhs)})")
        check(f"SELECT multirange_contains_elem({mr}, 3.0),elem_contained_by_multirange(9.0,{mr})")
        check(f"SELECT {mr} @> 4.0,5.0 <@ {mr},9.0 <@ {mr}, NULL::numeric <@ {mr}")
        check(f"SELECT multirange_contained_by_multirange('{{[1,2)}}',{mr})")
        check(f"SELECT {mr} && 'empty'::int8range", '42883')
        check(f"SELECT {mr} + '[1,2)'::numrange", '42883')
        check("SELECT '{(,)}'::datemultirange - '{[2020-03-01,2020-03-07)}'::datemultirange")
        check("SELECT '{(,)}'::nummultirange - '{[1,1],[3,4)}'::nummultirange")
        check("SELECT '{(,)}'::textmultirange @> 'cat'::text")
        check("SELECT unnest('{(,)}'::int8multirange - '{[1,2),[5,7)}'::int8multirange)")
        check(f"SELECT range_merge(numrange(1,3),{mr})", "42883")
        check(f"SELECT range_merge({mr},{mr})", "42883")
        check(f"SELECT multirange_contains_range({mr},{mr})", "42883")
        check(f"SELECT {mr} - NULL::nummultirange, {mr} @> NULL::numrange")
        check(f"SELECT range_merge({mr})")
        for a in ['{}', '{(,)}', '{(,1),[2,3),[5,)}', '{[1,1],[3,5]}', '{(1,3),(3,5)}']:
            for b in ['{(,)}', '{(,2],(3,)}', '{[1,5]}', '{(1,2),[3,3],[4,6]}', '{(3,5]}']:
                left, right = (f"'{s}'::nummultirange" for s in [a, b])
                check('SELECT ' + ','.join(f'{left} {op} {right}' for op in
                      ['-', '+', '*', '&&', '@>', '<@', '<<', '>>', '&<', '&>', '-|-']))
        for fmt in (0, 1):
            sql = 'SELECT unnest($1::nummultirange)'
            results.append((sql, _conversation(client, sql, 25, b'{[3,4),[1,2)}', 0, fmt)))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'data', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'multirange expansion and bounds checks matched PostgreSQL')
