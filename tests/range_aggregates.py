"""Check range aggregate types, text and binary results against PostgreSQL."""
from contextlib import closing
from itertools import product
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE spans (r numrange)"
    yield ("INSERT INTO spans VALUES ('[,)'), ('[3,]'), ('[,5)'), "
           "(numrange(1.1,2.2)), ('empty'), (numrange(1.7,1.7,'[]')), (NULL)")
    for clause in ('', ' WHERE false', ' WHERE r @> 4.0', ' WHERE r IS NULL'):
        yield 'SELECT range_intersect_agg(r), range_agg(r) FROM spans' + clause
    yield ("SELECT range_intersect_agg(r) FILTER (WHERE r @> 4.0), "
           "range_agg(r) FILTER (WHERE r IS NULL), range_agg(r) FILTER (WHERE isempty(r)) FROM spans")
    yield "SELECT range_agg(r)::text,range_intersect_agg(r)::text FROM spans WHERE r @> 4.0"
    yield "SELECT coalesce(range_agg(r),'{}'::nummultirange) FROM spans WHERE false"
    yield "SELECT range_agg(r),range_intersect_agg(r) FROM (VALUES ('[0,1]'::numrange), ('[0.00,1.00]'::numrange)) t(r)"
    yield "SELECT range_agg(r),range_intersect_agg(r) FROM (VALUES ('(0,1)'::numrange), ('(1,3)'::numrange), ('[1,1]'::numrange)) t(r)"
    yield "SELECT range_agg(r),range_intersect_agg(r) FROM (VALUES ('{}'::nummultirange)) t(r)"
    yield "SELECT range_agg(r),range_intersect_agg(r) FROM (VALUES (NULL::nummultirange)) t(r)"
    yield "CREATE TABLE reservations (room_id int, booked daterange)"
    yield ("INSERT INTO reservations VALUES (1,'[2026-01-01,2026-01-05)'),(1,'[2026-01-06,2026-01-08)'),"
           "(1,'[2026-01-05,2026-01-06)'),(2,NULL),(3,'empty'),(4,'(,2026-02-02]'),"
           "(4,'[2026-02-01,)'),(5,NULL),(5,'(,)')")
    yield ("SELECT room_id+0 AS k,range_agg(booked),range_intersect_agg(booked) "
           "FROM reservations GROUP BY room_id ORDER BY k")
    yield "CREATE TYPE letters AS RANGE (subtype=text, collation=\"C\")"
    yield "SELECT range_agg('[a,b)'::letters)::text"
    yield "SELECT range_intersect_agg(r)::text FROM (VALUES ('[a,l]'::letters), ('[f,z]'::letters)) t(r)"
    yield "SELECT range_agg(12)"
    yield "SELECT range_intersect_agg(true)"
    yield "SELECT range_agg(NULL)"
    yield "SELECT range_intersect_agg(NULL)"
    yield "SELECT range_agg(int4range(i, i+1)) FROM generate_series(1,20) g(i)"
    for ty, values in [
        ('int4range', ['empty', '(,)', '(,0]', '[2,5)', '[1,2)', '[4,)']),
        ('int8range', ['empty', '(,1)', '[1,2]', '(2,)', '[4294967296,4294967297]']),
        ('numrange', ['empty', '(,)', '(,1.00)', '[1.0,1.0]', '(1.0,2.00)', '[1,2]', '(2,)']),
        ('tsrange', ['empty', '(,2026-01-01)', '[2026-01-01,2026-03-01)']),
        ('tstzrange', ['empty', '(,2026-01-01)', '[2026-01-01,2026-03-01)']),
        ('datemultirange', ['{}', '{(,2025-01-02)}', '{[2025-01-01,2026-01-02)}']),
        ('int8multirange', ['{}', '{[4294967296,4294967299)}', '{[1,2),[4294967297,)}']),
        ('tsmultirange', ['{}', '{(,2025-01-02)}', '{[2025-01-01,2026-01-02)}']),
        ('tstzmultirange', ['{}', '{(,2025-01-02)}', '{[2025-01-01,2026-01-02)}']),
        ('nummultirange', ['{}', '{(,)}', '{[1,2], [5,9]}', '{(2,5)}', '{[1,3),(6,)}']),
        ('int4multirange', ['{}', '{(,)}', '{(,3),[10,20)}', '{[1,15),[18,)}']),
    ]:
        for a, b in product(values, repeat=2):
            yield (f"SELECT range_agg(r), range_intersect_agg(r) FROM "
                   f"(VALUES ('{a}'::{ty}), (NULL::{ty}), ('{b}'::{ty})) t(r)")


def observe(port):
    with closing(Client(port)) as client:
        for sql in statements():
            events = query(client, sql)
            yield sql, error_code(events) or frames(events)
        for oid, ty, literal in [(3904, 'int4range', b'(,7]'), (3906, 'numrange', b'[1.00,4.50]')]:
            sql = f"SELECT range_agg($1::{ty}),range_intersect_agg($1::{ty})"
            for target in [0, 1]:
                yield sql, _conversation(client, sql, oid, literal, 0, target)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port))
        finally:
            pg.kill()
        sq = Server(root / 'store', root)
        try:
            for left, right in zip(expected, observe(sq.port), strict=True):
                assert left == right, (left, right)
            # Squeal-only bounds and unsupported storage checks.
            with closing(Client(sq.port)) as client:
                for sql, code in [
                    ("CREATE TABLE blocked (r datemultirange)", "0A000"),
                    ("CREATE TABLE blocked AS SELECT range_agg(daterange('2000-01-01','2000-01-02')) FROM spans", "0A000"),
                    ("SELECT range_agg(int4range(i*2,i*2+1)) FROM generate_series(1,7000) g(i)", "54000"),
                ]:
                    events = query(client, sql)
                    assert error_code(events) == code, (sql, str(events)[:300])
        finally:
            sq.kill()
        print(len(expected), 'range aggregate checks matched PostgreSQL')
