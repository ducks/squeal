"""Compare query diagnostics with PostgreSQL, including character positions."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    queries = [
        'select * from nonesuch;',
        'select distinct from pg_database;',
        'select distinct;',
        'SELECT DISTINCT FROM pg_database',
        'delete from nonesuch;',
        'select null from pg_database group by datname for update;',
        'select null from pg_database group by grouping sets (()) for update;',
        'select null from pg_database group by () for share;',
        'select null from pg_database group by datname for no key update;',
        'select null from pg_database group by datname for key share;',
        'select /* π */ 1 from "missing target";',
        'delete from "Not Here" where false;',
        'select * from public.unknown_target;',
    ]
    result = []
    with closing(Client(port)) as client:
        for sql in queries:
            events = query(client, sql)
            error = next(e['fields'] for e in events if e['tag'] == 'E')
            result.append((sql, tuple(error.get(k) for k in 'CMP')))
    return result


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        errors = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in errors:
            print(a[0], a[1], b[1])
        assert not errors, len(errors)
        print(len(actual), 'query errors matched PostgreSQL')
