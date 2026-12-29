"""Compare the PostgreSQL date order matrix, range errors and local calendar."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/date.sql'
    matrix = path.read_text().split("SET datestyle TO iso;", 1)[1].split("RESET datestyle;", 1)[0]
    queries = ["SET datestyle TO iso"] + [
        line.split(';')[0] for line in matrix.splitlines()
        if line.startswith(("SET ", "SELECT "))
    ]
    assert len(queries) > 120
    queries.extend([
        "BEGIN", "SET LOCAL datestyle TO ymd", "SELECT date '21-10-11'",
        "ROLLBACK", "SHOW DateStyle", "select date '01/02/03'",
        "select date '2024.060', date 'J2451545', date '010203'",
        "select date 'yesterday' - current_date, date 'tomorrow' - date 'today'",
        "set timezone to 'America/Los_Angeles'",
        "select current_date, date 'today', date 'now'",
        "select isfinite('today'::date),isfinite('-infinity'::date),isfinite(null::date)",
        "select isfinite('infinity'::timestamp),isfinite('epoch'::timestamptz)",
        "select 'infinity'::date - current_date",
        "select date '5874897-12-31' - date '4714-11-24 BC'",
        "select 'bad'::date", "select date '2001-02-29'",
    ])
    results = []
    with closing(Client(port)) as client:
        for sql in queries:
            events = query(client, sql)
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
        print(len(actual), 'date input comparisons matched PostgreSQL')
