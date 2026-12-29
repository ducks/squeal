"""Differential checks for built-in and user-defined range operators."""
from contextlib import closing
from itertools import product
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def cases():
    yield 'CREATE TYPE letters AS RANGE (subtype=text, collation="C")'
    yield 'CREATE TYPE fractions AS RANGE (subtype=float8)'
    yield "SELECT letters('a','z')::text, public.letters('a','b','[]')::text"
    yield "SELECT 'q'::text <@ letters('a','z'), letters('d','e') && letters('a','g')"
    yield "SELECT (letters('a','z') - letters('r',null))::text"
    yield "SELECT fractions(-1.25,3.4)::text, fractions(1,2) @> 1::float8"
    yield "SELECT tsrange('2022-01-01','2022-01-10') @> timestamp '2022-01-01'"
    yield "SELECT timestamptz '2022-01-01 00:00+00' <@ tstzrange(null, null)"
    yield "SELECT int4range(1,10) && '[2,5)', '(1,4)' -|- int4range(4,6)"
    yield "SELECT NULL::int4range @> 2, NULL::int4 <@ int4range(NULL,NULL)"
    yield "SELECT int4range(1,4) + 'empty', range_merge(int4range(1,2),int4range(3,5))"
    yield "SELECT int4range(2,1)"
    yield "SELECT int4range(2,4,'xxx')"
    yield "SELECT int4range(2,4,null)"
    yield "SELECT int4range(1,2147483647,'[]')"
    yield "SELECT int8range(1,9223372036854775807,'[]')"
    yield "SELECT int4range(1::bigint,2)"
    yield "SELECT int4range(1,2) @> 1::bigint"
    yield "SELECT int8range(1,2) && int4range(1,2)"
    yield "SELECT daterange('-infinity','2000-01-01','()'), daterange('2000-01-01','infinity','[]')"
    yield "SELECT pg_catalog.int4range(1,3,'[]'),pg_catalog.range_adjacent(int4range(1,3),int4range(3,4))"
    yield "CREATE TABLE intervals (r int4range)"
    yield "INSERT INTO intervals SELECT int4range(g, g+3, '(]') FROM generate_series(-10, 10) g"
    yield "SELECT count(*) FROM intervals WHERE r @> 5"
    yield "SELECT lower(r), upper(r) FROM intervals WHERE r -|- int4range(-2,4) ORDER BY r"
    for flags in ('[)', '[]', '(]', '()'):
        yield (f"SELECT int4range(1,4,'{flags}'), int4range(5,6,'{flags}'), "
               f"int8range(10000000000,20000000000,'{flags}'), "
               f"daterange('2020-02-28','2020-03-01','{flags}')")
    for ty, point, inputs in [
        ('int4range', '1', ['empty', '(,)', '(,0]', '[1,1]', '[1,2)', '(1,3]', '[2,)', '[0,5)']),
        ('int8range', '1::bigint', ['empty', '(,)', '(,1)', '[1,1]', '[2,)', '[0,5)']),
        ('daterange', "date '2020-03-01'", ['empty', '(,)', '(,2020-02-29]', '[2020-03-01,)', '[2020-02-28,2020-03-02)']),
    ]:
        ranges = [f"'{value}'::{ty}" for value in inputs]
        for r in ranges:
            yield (f'SELECT lower({r}),upper({r}),lower_inc({r}),upper_inc({r}),'
                   f'lower_inf({r}),upper_inf({r}),isempty({r}),{point} <@ {r},{r} @> {point}')
        for a, b in product(ranges, repeat=2):
            predicates = ', '.join(f'{a} {op} {b}' for op in '@> <@ -|- && << >> &< &> *'.split())
            yield f'SELECT {predicates}, range_merge({a},{b})'
            yield f'SELECT {a} + {b}'
            yield f'SELECT {a} - {b}'


def observe(port):
    with closing(Client(port)) as client:
        for sql in cases():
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
            for sql, left, right in zip(cases(), expected, observe(server.port), strict=True):
                assert left == right, (sql, left, right)
        finally:
            server.kill()
        print(len(expected), 'range operator checks matched PostgreSQL')
