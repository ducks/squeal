"""Compare named multiranges with array, composite and bit-string bounds."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            columns = [c['name'] for e in events if e['tag'] == 'T' for c in e['columns']]
            if code and columns:
                print('RowDescription before error', sql, columns)
            details = [(e['tag'], e['fields']['M']) for e in events if e['tag'] in ('N', 'E')]
            results.append((sql, rows(events), columns if not code else [], details,
                            [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql'
            prerequisites = (source / 'rangetypes.sql').read_text().splitlines()
            for name in ('arrayrange', 'varbitrange'):
                check(next(line for line in prerequisites if line.startswith(f'create type {name} ')))
            block = (source / 'multirangetypes.sql').read_text().split(
                '-- Multiranges of arrays')[1].split('-- OUT/INOUT/TABLE functions')[0]
            statements = re.findall(r'^(?:create|select|alter|drop|set|reset) [^;]+;', block, re.M)
            assert len(statements) == 12
            for i, sql in enumerate(statements):
                check(sql, {1: '22000', 7: '42P16'}.get(i))
            check("CREATE TYPE vertex AS (x int, y int, z int)")
            check("CREATE TYPE pathrange AS RANGE (subtype=vertex)")
            check("CREATE TABLE spans (id int, a arraymultirange, b varbitmultirange, c pathmultirange)")
            check("""INSERT INTO spans VALUES
                (1, arraymultirange(arrayrange(array[1,2], array[2,1])),
                 '{(01,10),[10,11)}', pathmultirange(pathrange(row(1,2,3), row(4,5,6)))),
                (2, '{["{1,2}","{1,NULL}"]}', '{[0,1]}', '{["(1,2,)","(4,5,6)"]}'),
                (3, '{(,{1}),[{3},)}', '{(,01],[10,)}', '{(,"(-1,1,0)"]}'),
                (4, '{}', '{}', '{}'), (5, NULL, NULL, NULL)""")
            check("DROP TYPE pathrange", '2BP01')
            check("DROP TYPE vertex", '2BP01')
        check("SELECT * FROM spans ORDER BY id")
        check("SELECT lower(a), upper(b), row_to_json(upper(c)) FROM spans ORDER BY id")
        check("SELECT array[1,NULL] <@ a, b @> '10'::varbit FROM spans ORDER BY id")
        for col in 'abc':
            check(f"SELECT range_agg({col}), range_intersect_agg({col}) FROM spans")
            check(f"SELECT {col} FROM spans EXCEPT ALL SELECT {col} FROM spans WHERE id=1 ORDER BY 1")
        if restart:
            check("DROP TABLE spans")
            check("DROP TYPE vertex CASCADE")
            check("CREATE TYPE pathmultirange AS ENUM ('reused')")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                sq = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(sq.port, restart))
                finally:
                    sq.kill()
            bad = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not bad, bad[:10]
            print(layout, len(actual), 'multirange subtype observations matched PostgreSQL')
