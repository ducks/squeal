"""Compare AT TIME ZONE conversions against pinned PostgreSQL."""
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
    opening = text.split('-- timestamps at different timezones')[1].split('-- Daylight')[0]
    forward = text.split('-- Test behavior with a dynamic')[1].split('SELECT make_timestamptz')[0]
    reverse = text.split("SET TimeZone to 'Europe/Moscow';")[1].split('-- Test LOCAL')[0]
    upstream = [line for part in (opening, forward, reverse) for line in part.splitlines()
                if line.startswith("SET ") or line.startswith("SELECT ") and
                (part != reverse or 'AT TIME ZONE' in line)]
    assert len(upstream) == 84
    yield from upstream
    yield "SET datestyle TO 'ISO, MDY'"
    for zone in ['UTC', 'America/Los_Angeles']:
        yield f"SET timezone TO '{zone}'"
        yield "SELECT (CAST('1978-07-07 19:38 America/New_York' AS TIMESTAMP WITH TIME ZONE) AT LOCAL)"
        yield "SELECT (TIMESTAMP '1978-07-07 19:38' AT LOCAL)"
        yield "SELECT timezone(timestamp '2026-03-08 02:30'), timezone(timestamptz '2026-11-01 09:00+00')"
        yield "SELECT date '2000-01-01' AT TIME ZONE 'America/New_York'"
    for z in ["'america/new_york'", "'Australia/Lord_Howe'", "'MSK'", "'EST'", "'GMT+2'",
              "'+02:30'", "interval '-02:30'", "interval '25 hours'", "interval '1 day'", "interval 'infinity'",
              "'Unknown/Zone'", 'NULL::text']:
        yield f"SELECT timestamp '2001-07-01 00:30' AT TIME ZONE {z}"
        yield f"SELECT timezone({z}, timestamptz '2001-07-01 00:30+00')"
    yield "SELECT timestamp 'infinity' AT TIME ZONE 'Bogus', timestamptz '-infinity' AT TIME ZONE 'BAD'"
    yield "SELECT NULL::timestamp AT TIME ZONE 'Bogus', NULL AT TIME ZONE 'UTC'"
    yield "SELECT timestamp '2026-03-08 02:30' AT TIME ZONE 'America/New_York' AT TIME ZONE 'UTC'"
    yield "SELECT timestamptz '4713-01-01 00:00+00 BC' AT TIME ZONE interval '-1000 hours'"
    yield "SELECT timestamp '1881-12-10' AT TIME ZONE 'Asia/Singapore'"
    yield "SELECT timestamp '1881-12-10' AT TIME ZONE 'Pacific/Honolulu'"
    yield "SELECT timestamp '1881-12-10' AT TIME ZONE 'Europe/Paris'"
    yield "CREATE TEMP TABLE instants (stamp timestamp, zone text)"
    yield "INSERT INTO instants VALUES ('2020-10-04 02:15', 'Australia/Lord_Howe'), ('2020-10-04 02:15', 'UTC')"
    yield "SELECT stamp AT TIME ZONE zone FROM instants ORDER BY zone"
    yield "SET timezone_abbreviations TO 'Australia'"
    yield "SELECT timezone('EST', timestamp '2023-06-20'), timezone('CST', timestamptz '2023-06-20')"


def observe(port):
    observations = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            columns = [(c['name'], c['oid'], c['modifier']) for event in events
                       if event['tag'] == 'T' for c in event['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDPH') for e in events if e['tag'] == 'E']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            # Failed statements can produce a RowDescription before execution.
            observations.append((sql, columns if not errors else None, rows(events), tags, errors))

        for sql in statements():
            record(sql, query(client, sql))
        sql = "SELECT $1::timestamp AT TIME ZONE $2::text, $3::timestamptz AT LOCAL"
        events = client.named_parse(sql, 'at_zone')
        assert not error_code(events), events
        events += client.named_describe('at_zone')
        events += client.named_bind('at_zone', values=(b'2020-05-02', b'Asia/Kathmandu', b'2021-01-01 00:10+00'))
        if not error_code(events):
            events += client.named_execute()
        client.sync()
        record(sql, events)
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-at_zone-') as tmp:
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
        print(len(actual), 'timestamp AT TIME ZONE observations matched PostgreSQL')
