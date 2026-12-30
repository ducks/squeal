"""Compare explicit date_trunc and timestamptz date_bin against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    yield "SET TimeZone='America/Los_Angeles'"
    yield "SET DateStyle='Postgres, MDY'"
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    selected = [sql for sql in re.findall(r'^SELECT\b[^;]*;', source.read_text(), re.I | re.M)
                if re.search(r'\b(date_bin|date_trunc)\(', sql, re.I)]
    assert len(selected) == 22, selected
    yield from selected
    yield "SET DateStyle='ISO, MDY'"
    yield "SET TimeZone='UTC'"
    for zone in ['America/New_York', 'Australia/Lord_Howe', 'Asia/Kathmandu', 'GMT+3',
                 'MSK', 'VET', 'PST', 'UTC', 'America/Does_not_exist']:
        for field in ['day', 'hour', 'second']:
            yield f"SELECT date_trunc('{field}', timestamptz '2011-03-27 09:44:21.123456+00', '{zone}')"
    for unit in ['millennium', 'century', 'decade', 'year', 'quarter', 'month',
                 'week', 'day', 'hour', 'minute', 'second', 'ms', 'us']:
        yield f"SELECT date_trunc('{unit}', timestamptz '2001-01-01 00:19:09.179349+00', 'America/Havana')"
    for local in ['2024-11-03 01:39:01-04', '2024-11-03 01:39:01-05', '2024-03-10 09:01-04']:
        for unit in ['hour', 'day', 'week']:
            yield f"SELECT date_trunc('{unit}', timestamptz '{local}', 'America/New_York')"
    yield "SELECT date_trunc('day', timestamptz '2018-11-04 14:00+00', 'America/Sao_Paulo')"
    yield "SELECT date_trunc('day', timestamptz '205000-03-30 14:00+00', 'Europe/Helsinki')"
    yield "SELECT date_trunc('minute', timestamptz '4714-11-24 00:01+00 BC', 'America/Los_Angeles')"
    yield "SELECT date_trunc('day', timestamptz '294276-12-31 23:59:59+00', 'Asia/Kathmandu')"
    yield "SELECT date_trunc('day', NULL::timestamptz, 'Bogus'), date_trunc('hour', now(), NULL)"
    yield "SELECT date_trunc('bad', timestamptz 'infinity', 'Bogus')"
    yield "SELECT date_trunc('hour', timestamptz '-infinity', 'Asia/Kathmandu')"
    yield "SELECT date_trunc('day', timestamptz '2001-01-01+11', 'UTC')"
    yield "SELECT date_trunc('day', timestamptz '2001-01-01-08', 'UTC')"
    yield "SELECT date_bin('15 minutes', timestamptz 'epoch', '1969-12-31 23:59:59+00')"
    yield "SELECT date_bin(interval '1 day', timestamptz 'infinity', timestamptz 'infinity')"
    yield "SELECT date_bin(interval '1 day', timestamptz 'epoch', timestamptz 'infinity')"
    yield "SELECT date_bin(interval '1 day', timestamptz 'epoch', NULL::timestamptz)"
    yield "SET TimeZone='America/Los_Angeles'"
    yield "SELECT date_trunc('day', '2020-07-16 22:21', 'PST')"
    yield "SELECT date_trunc('day', '2020-07-16 22:21', 'LMT')"
    yield "SELECT date_trunc('day', timestamp '2020-07-16 22:21', 'UTC')"
    yield "SELECT date_trunc('day', date '2020-07-16', 'Europe/Paris')"
    yield "SELECT date_bin('1 day', '2020-07-16 22:21', '2020-07-16')"
    yield "SELECT date_bin('1 day', timestamp '2020-07-16 22:21', timestamptz '2020-07-16')"
    yield "SELECT date_bin('1 day', timestamp '2020-07-16 22:21', '2020-07-16')"
    yield "SELECT date_bin('1 day', date '2020-07-16', date '2020-07-15')"
    yield "SELECT date_trunc('day', '2020-07-16 22:21')"
    yield "SELECT date_trunc('day'::text, NULL)"
    yield "SELECT date_bin('1 day', date '2020-07-16', timestamp '2020-07-15')"
    yield "SELECT date_bin('1 day', timestamp '2020-07-16', date '2020-07-15')"
    yield "SELECT date_bin('1 day', '2020-07-16 22:21', date '2020-07-15')"
    yield "SELECT date_trunc('year', timestamptz '2011-08-10 18:00 UTC', 'MSK')"
    yield "SELECT date_trunc('day', timestamptz '2011-08-10 18:00 UTC', 'VET')"
    yield "SELECT date_trunc('day', timestamptz '2021-08-10 18:00 UTC', 'VET')"
    yield "SELECT date_trunc('day', timestamptz '2021-08-10 18:00 UTC', 'PST')"
    yield "SET TimeZone='Europe/Moscow'"
    yield "SELECT date_trunc('year', timestamptz '2011-08-10 18:00 UTC', 'MSK')"
    yield "SET TimeZone='America/Los_Angeles'"
    yield "SET timezone_abbreviations TO 'Australia'"
    yield "SELECT date_trunc('day', timestamptz '2020-07-16 22:20+00', 'EST')"
    yield "CREATE TEMP TABLE zones (name text)"
    yield "INSERT INTO zones VALUES ('UTC'), ('Asia/Kathmandu'), ('Australia/Sydney')"
    yield "SELECT name, date_trunc('day', timestamptz '2018-01-01 22:59+00', name) FROM zones ORDER BY name"


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            code = error_code(events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(key) for key in 'CMDHP') for e in events if e['tag'] == 'E']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, [] if code else fields, rows(events), tags, errors))

        for sql in statements():
            record(sql, query(client, sql))
        sql = "SELECT date_trunc($1::text, $2::timestamptz, $3::text)"
        events = client.named_parse(sql, 'trunc')
        assert not error_code(events), events
        events += client.named_describe('trunc')
        events += client.named_bind('trunc', values=(b'day', b'2024-03-10 12:00+00', b'America/New_York'))
        if not error_code(events):
            events += client.named_execute()
        client.sync()
        record(sql, events)
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-zoned-trunc-') as tmp:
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
        differences = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not differences, (len(differences), differences[:8])
        print(len(actual), 'zoned truncation and bin observations matched PostgreSQL')
