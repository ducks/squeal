"""Check additional range input functions and storage against pinned PostgreSQL."""
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference

CASES = [
    ('numrange', 3906, '(1.50,2.75]'),
    ('tsrange', 3908, '[2018-01-02 10:00,2019-02-01 02:03:04)'),
    ('tstzrange', 3910, '[2018-01-02 10:00+05,2019-02-01 02:03:04+00]'),
    ('daterange', 3912, '(2024-02-28,2024-03-01]'),
    ('int8range', 3926, '(2147483648,9999999999]'),
]


def observe(port, restarted):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restarted:
            check("SELECT t.oid,t.typname,t.typinput,r.rngsubtype FROM pg_type t "
                  "JOIN pg_range r ON t.oid = r.rngtypid ORDER BY t.oid")
            check("SELECT '[9223372036854775807,9223372036854775807]'::int8range", '22003')
            check("SELECT '[5.5,1.2]'::numrange", '22000')
            check("SELECT '(2024-01-01,2024-01-02)'::daterange, '[-infinity,infinity]'::daterange")
        for name, oid, literal in CASES:
            table = f'values_{name}'
            if not restarted:
                check(f"SELECT range_in('{literal}',{oid},-1),'{literal}'::{name}::text")
                check(f'CREATE TABLE {table}(i int,v {name})')
                check(f"INSERT INTO {table} VALUES(1,'{literal}'),(2,'empty'),(3,'(,)'),(4,NULL)")
                events = client.parse("SELECT $1", [oid])
                events += client.describe('S')
                events += client.bind([literal.encode()], [0], [1])
                events += client.describe('P')
                events += client.execute()
                assert error_code(events) is None, events
                results.append((name, frames(events)))
                client.sync()
                if name != 'numrange':
                    value = next(bytes.fromhex(e['value_hex'][0]) for e in events if e['tag'] == 'D')
                    events = client.bind([value], [1], [0]) + client.execute()
                    assert error_code(events) is None, events
                    results.append((name, frames(events)))
                    client.sync()
            check(f'SELECT i,v FROM {table} ORDER BY v,i')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=1000)
                try:
                    if not restart:
                        actual = []
                    actual += observe(server.port, restart)
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
        print(len(actual), 'comparisons matched per layout')
