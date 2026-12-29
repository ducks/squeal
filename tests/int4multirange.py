"""Compare canonical integer multiranges and positional predicates with PostgreSQL."""
from contextlib import closing
from itertools import product
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "SELECT int4multirange(), int4multirange('empty'::int4range)"
    yield "SELECT int4multirange(int4range(3,6),int4range(1,3),int4range(5,7))"
    yield "SELECT int4multirange('(,0)', '[5,)', 'empty', '[1,4]')"
    yield "SELECT int4multirange(NULL::int4range)"
    yield "SELECT int4multirange(int4range(1,3), NULL::int4range)"
    yield "SELECT NULL::int4range && int4multirange(), int4multirange() @> NULL::int4range"
    yield "SELECT int4multirange(2)"
    ranges = [f"'{v}'::int4range" for v in
              ['empty', '(,)', '(,0)', '[0,1)', '[1,3)', '[2,4)', '[3,6)', '[6,)']]
    multis = [f"'{v}'::int4multirange" for v in
              ['{}', '{(,)}', '{(,0),[3,)}', '{[0,1),[3,6)}', '{[1,3)}', '{[6,)}']]
    for a, b in product(ranges + multis, repeat=2):
        if a in multis or b in multis:
            yield 'SELECT ' + ','.join(f'{a} {op} {b}' for op in
                                        ('@>', '<@', '&&', '<<', '>>', '&<', '&>', '-|-'))


def observe(port):
    with closing(Client(port)) as client:
        for sql in statements():
            events = query(client, sql)
            yield error_code(events) or frames(events)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port))
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = list(observe(server.port))
        finally:
            server.kill()
        for sql, left, right in zip(statements(), expected, actual, strict=True):
            assert left == right, (sql, left, right)
        print(len(actual), 'integer multirange checks matched PostgreSQL')
