"""Compare the PostgreSQL timestamp spellings, diagnostics and transaction clock."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port):
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamp.sql'
    queries = ["SET datestyle TO 'Postgres, MDY'"]
    for line in path.read_text().splitlines():
        if line.startswith("INSERT INTO TIMESTAMP_TBL VALUES ('") and "'now'" not in line:
            queries.append("SELECT timestamp " + line.split("VALUES (")[1].split(");")[0])
        elif line.startswith(("set datestyle", "reset datestyle")):
            queries.append(line)
    assert len(queries) > 60
    queries.extend([
        "BEGIN", "SET LOCAL timezone TO 'America/Los_Angeles'",
        "SELECT timestamp 'now' = current_timestamp::timestamp",
        "SELECT timestamp 'tomorrow' = timestamp 'tomorrow EST'",
        "ROLLBACK", "SELECT timestamp '2000-02-29 12:00 AM'",
        "SELECT timestamp '2001-02-29 12:00 UTC'",
        "SELECT timestamp '2001-01-01 00:00 Nehwon/Lankhmar'",
        "SELECT timestamp '1999-12-31 23:59:59.9999995'",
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
        print(len(actual), 'timestamp input comparisons matched PostgreSQL')
