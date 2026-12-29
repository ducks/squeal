"""Compare relative timestamptz dates, stable clocks and zone-aware input."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    text = path.read_text()
    yield "SET timezone TO 'America/Los_Angeles'"
    yield "SET datestyle TO 'Postgres, MDY'"
    opening = text.split('-- timestamps at different timezones')[0]
    queries = [line for line in opening.splitlines() if line.endswith(';') and not line.startswith('--')]
    assert len(queries) >= 50
    yield from queries
    yield "SELECT d1 FROM timestamptz_tbl ORDER BY d1"
    for line in text.split('-- timestamps at different timezones')[1].split('-- Check date conversion')[0].splitlines():
        if line.startswith(("INSERT INTO TIMESTAMPTZ_TBL", "SELECT pg_input", "SELECT * FROM pg_input")):
            yield line
    section = text.split('-- Check date conversion and date arithmetic')[1].split('-- Currently unsupported')[0]
    yield from (line for line in section.splitlines() if line.startswith('INSERT INTO TIMESTAMPTZ_TBL'))
    yield "SELECT d1 FROM timestamptz_tbl ORDER BY d1"
    alternate = text.split('-- Alternative field order')[1].split('SELECT d1 FROM')[0]
    yield from (line for line in alternate.splitlines() if line.startswith('SELECT '))
    yield "SET datestyle TO 'ISO, MDY'"
    for zone in ['UTC', 'America/Los_Angeles']:
        yield f"SET timezone TO '{zone}'"
        yield 'BEGIN'
        yield "SELECT timestamptz 'now' = current_timestamp, 'now'::text::timestamptz = now()"
        yield "SELECT timestamptz 'today' = current_date::timestamptz"
        yield "SELECT timestamptz 'today', timestamptz ' YeSterDay ', timestamptz 'tomorrow'"
        yield "SELECT timestamptz 'today 12:30 PM EST', timestamptz 'today 23:00:00+05:30'"
        yield "SELECT timestamptz 'yesterday America/New_York', timestamptz 'tomorrow 24:00 UTC'"
        yield "SELECT timestamptz 'today GMT+8', timestamptz 'tomorrow zulu'"
        yield "SELECT timestamptz_in('now',0,-1) = current_timestamp"
        yield "SELECT '{today,tomorrow}'::timestamptz[]"
        yield 'ROLLBACK'
    yield "SET timezone_abbreviations TO 'Australia'"
    yield "SELECT timestamptz 'tomorrow EST', timestamptz 'today CST'"
    yield "RESET timezone_abbreviations"
    yield "SELECT timestamptz '2026-03-08 02:30:00 America/New_York'"
    yield "SELECT timestamptz '2026-11-01 01:30:00 America/New_York'"
    yield "SELECT timestamptz '20500710 173201 Europe/Helsinki'"
    yield "SELECT timestamptz '20500110 173201 Europe/Helsinki'"
    for bad in ['NOW UTC', 'now 09:00', 'today +19', 'today NoSuchZone', 'today 25:00']:
        yield f"SELECT timestamptz '{bad}'"


def observe(port):
    observations = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            columns = [(c['name'], c['oid'], c['modifier']) for event in events
                       if event['tag'] == 'T' for c in event['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDPH') for e in events if e['tag'] == 'E']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            observations.append((sql, columns, rows(events), tags, errors))

        for sql in statements():
            record(sql, query(client, sql))
        sql = "SELECT $1::timestamptz = now(), $2::timestamptz = current_date::timestamptz"
        events = client.named_parse(sql, 'relative')
        assert not error_code(events), events
        events += client.named_describe('relative')
        events += client.named_bind('relative', values=(b'now', b'today'))
        if not error_code(events):
            events += client.named_execute()
        client.sync()
        record(sql, events)
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-relative-') as tmp:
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
        differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in differences:
            print(a[0], str(a[1:])[:350], str(b[1:])[:350])
        assert not differences, len(differences)
        print(len(actual), 'relative and zoned timestamp observations matched PostgreSQL')
