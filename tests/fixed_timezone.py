"""Compare session offsets with PostgreSQL, including the range regression."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    queries = ["SET timezone TO 'UTC'", "BEGIN"]
    for hours in ['-08', '0', '+05.5', '3.75', '-3.5', '0.001', '<-08>+08']:
        queries.extend([
            f"SET LOCAL timezone TO '{hours}'", "SHOW timezone",
            "SELECT current_setting('TimeZone')",
            "SELECT timestamptz 'epoch', timestamp '2000-01-01'::timestamptz",
            "SELECT timestamptz '2001-01-01 01:00+01'::timestamp",
            "SELECT timetz '12:00:00'",
            "SET LOCAL datestyle TO 'Postgres, MDY'",
            "SELECT timestamptz 'epoch'",
            "SET LOCAL datestyle TO 'ISO, MDY'",
        ])
    queries.extend(["ROLLBACK", "SHOW timezone","SET datestyle TO 'Postgres, MDY'"])
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
    block = path.read_text().split('-- test tstz ranges')[1].split('-- CREATE TYPE')[0]
    queries.extend(line for line in block.splitlines() if line.startswith(('select ', 'set ')))
    queries.extend(["SHOW timezone", "SET timezone TO 'NaN'"])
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
        print(len(actual), 'fixed zone comparisons matched PostgreSQL')
