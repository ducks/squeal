"""Compare standalone session waits and statement timeouts."""
import time
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    queries = [
        "SELECT pg_sleep(NULL)", "SELECT pg_sleep(0)", "BEGIN",
        "SELECT pg_sleep(0.04) AS waited",
        "SELECT timestamp 'now' = current_timestamp::timestamp", "COMMIT",
        "SET statement_timeout = 25", "SELECT pg_sleep(1)",
        "RESET statement_timeout", "SELECT 1",
    ]
    results = []
    with closing(Client(port)) as client:
        for sql in queries:
            start = time.monotonic()
            events = query(client, sql)
            elapsed = time.monotonic() - start
            if '0.04' in sql:
                assert elapsed >= 0.04, elapsed
            if sql == 'SELECT pg_sleep(1)':
                assert error_code(events) == '57014', events
            if error_code(events):
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, tuple(error.get(k) for k in 'CMDPH')))
            else:
                results.append((sql, frames(events)))
    return results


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
        print(len(actual), 'session sleep comparisons matched PostgreSQL')
