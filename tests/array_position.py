"""Exercise the two-argument PostgreSQL array_position function."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            if code == '0A000':
                # The reference folds this constant before RowDescription.
                assert fields == ([('array_position', 23, 4, -1)] if native else [])
                fields = []
            results.append((sql, fields, rows(events)))

        for args in [
            "'{2026-01-02,2026-04-01}'::date[], '2026-04-01'::date",
            "'{a,b}'::bytea[], 'b'::bytea",
            "'{01234567-89ab-cdef-0123-456789abcdef}'::uuid[], '01234567-89ab-cdef-0123-456789abcdef'",
            "'3 2 3'::int2vector, 3::int2", "'3 2 3'::int2vector, 2",
            "'3 2 3'::int2vector, '2'", "'3 2 3'::int2vector, 40000::int8",
            "'3 2 3'::int2vector, NULL", "''::int2vector, 0", "NULL::int2vector, 0",
            "'1 42 9'::oidvector, 42::oid", "'1 42 9'::oidvector, 9",
            "'{3,2,3}'::int[], 3", "'{3,2,3}'::smallint[], 2",
            "'[-2:0]={2,NULL,9}'::bigint[], NULL", "'[5:7]={3,4,9}'::int[], 9",
            "'{雪,élan}'::text[], 'élan'", "'{one,two}'::varchar[], 'two'::text",
            "'{f,t,NULL}'::boolean[], true", "'{}'::int[], 2", "NULL, NULL",
            "'{a,NULL}'::text[], NULL", "'{1,2}', 2",
        ]:
            check(f'SELECT pg_catalog.array_position({args})')
        check("SELECT array_position('{{1,2}}'::int[], 2)", '0A000')
        check("SELECT array_position('3 2'::int2vector, true)", '42883')
        check('SELECT array_position(1, 1)', '42883')
        check('CREATE TABLE parts (attnum smallint)')
        check('INSERT INTO parts VALUES (1),(2),(3)')
        check("SELECT attnum FROM parts ORDER BY array_position('2 3 1'::int2vector, attnum)")
        sql = "SELECT array_position('3 2 1'::int2vector, $1)"
        results.append((sql, _conversation(client, sql, 21, b'3', 0, 1)))
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-position-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 's', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'array_position observations matched PostgreSQL')


if __name__ == '__main__':
    main()
