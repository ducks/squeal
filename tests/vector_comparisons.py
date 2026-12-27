"""Scalar ANY, SOME and ALL on int2vector and oidvector against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, normalized(events) if code is None else code))

        for ty, scalar, values, oid in [
            ('int2vector', '2::int2', '-32768 2 0 2 32767', 22),
            ('oidvector', "'4294967295'::oid", '0 1 4294967295', 30),
        ]:
            for vector in [f"'{values}'::{ty}", f"''::{ty}", f'NULL::{ty}']:
                for left in [scalar, "'1'", 'NULL']:
                    for quantifier in ['ANY', 'SOME', 'ALL']:
                        expressions = [f'{left} {op} {quantifier}({vector})'
                                       for op in ['=', '<>', '<', '<=', '>', '>=']]
                        check('SELECT ' + ', '.join(expressions))
            check(f"SELECT true = ANY('1'::{ty})", '42883')
            sql = f'SELECT {scalar} = ANY($1)'
            results.append((sql, _conversation(client, sql, oid, values.encode(), 0, 1)))
            sql = f"SELECT $1 <> ALL('{values}'::{ty})"
            results.append((sql, _conversation(client, sql, 0, b'2', 0, 0)))

        check("SELECT 2 = ANY('1 2'::int2vector), 3::bigint > ALL('1 2'::int2vector)")
        check("SELECT 1 = ANY('12'::text)", '42809')
        check("CREATE TABLE attributes (rel int, num smallint)")
        check("CREATE TABLE indexes (rel int, keys int2vector)")
        check("INSERT INTO attributes VALUES (1,1),(1,2),(1,3),(1,NULL),(2,1),(3,1)")
        check("INSERT INTO indexes VALUES (1,'3 1 3'),(2,''),(3,NULL)")
        check("SELECT coalesce(a.num,NULL) FROM indexes i JOIN attributes a "
              "ON a.rel = i.rel AND a.num = ANY(i.keys) ORDER BY a.num")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-vector-comparisons-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'store', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'catalog vector observations matched')


if __name__ == '__main__':
    main()
