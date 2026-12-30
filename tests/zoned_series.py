"""Compare timestamp instant series and calendar arithmetic with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    yield "SET DateStyle='Postgres, MDY'"
    yield "SET TimeZone='America/Los_Angeles'"
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    block = source.read_text().split('-- generate_series for timestamptz')[1].split('RESET TimeZone;')[0]
    selected = re.findall(r'^(?:select|set)\b[^;]*;', block, re.I | re.M)
    assert len(selected) == 11
    yield from selected
    yield "RESET TimeZone;"
    yield "SET DateStyle='ISO, MDY'"
    yield "SET TimeZone='UTC'"
    for zone, start in [('America/New_York', '2024-03-09 07:30+00'),
                        ('America/New_York', '2024-11-02 05:30+00'),
                        ('Australia/Sydney', '2024-10-04 16:30+00'),
                        ('Asia/Kathmandu', '2020-01-31 01:00+00')]:
        for step in ('1 day', '24 hours', '1 month 1 day 03:30'):
            yield f"SELECT date_add('{start}', '{step}', '{zone}'), date_subtract('{start}', '{step}', '{zone}')"
            yield (f"SELECT generate_series(timestamptz '{start}', 'infinity', "
                   f"interval '{step}', '{zone}') LIMIT 4")
    yield "SELECT generate_series('2020-01-01', '2020-01-03', '1 day', 'UTC')"
    yield "SELECT generate_series('2020-01-01', '2020-01-03', interval '1 day')"
    yield "SELECT generate_series(date '2020-01-01', date '2020-01-03', '1 day')"
    yield "SELECT generate_series(timestamp '2020-01-01', date '2020-01-03', '1 day')"
    yield "SELECT generate_series(timestamp '2020-01-01', timestamptz '2020-01-03', '1 day')"
    yield "SELECT * FROM generate_series('epoch','epoch','0 hours','Bad/Zone')"
    yield "SELECT * FROM generate_series('epoch','epoch','0 hours',NULL)"
    yield "SELECT * FROM generate_series(NULL::timestamptz,'epoch','0 hours','Bad/Zone')"
    yield "SELECT generate_series('epoch', 'infinity', '0 hours', 'UTC') LIMIT 0"
    yield "SELECT date_add('epoch','1 day','Bad/Zone')"
    yield "SELECT date_add(NULL,'1 day','Bad/Zone'), date_subtract('epoch','1 day',NULL)"
    yield "SELECT date_add('infinity','-infinity')"
    yield "SELECT date_subtract('epoch','infinity')"
    yield "SET TimeZone='America/New_York'"
    yield "SELECT date_add(date '2024-03-10', '1 day'), date_subtract(timestamp '2024-03-11', '1 day')"
    yield "SELECT * FROM generate_series(timestamptz '2024-03-09', '2024-03-12', '1 day')"
    yield "SELECT generate_series(timestamptz '2024-03-11', '-infinity', '-1 day') LIMIT 3 OFFSET 1"
    yield "SELECT * FROM generate_series(timestamptz '2024-01-01','2024-02-01','1 month -30 days')"
    yield "SELECT generate_series(timestamptz '294276-12-31 00:00+00', 'infinity', '1 day', 'UTC') LIMIT 1"
    yield "CREATE TEMP TABLE zones (name text)"
    yield "INSERT INTO zones VALUES ('UTC'), ('America/New_York')"
    yield ("SELECT name, t, date_subtract(t, '1 day', name) FROM zones, "
           "generate_series('2024-03-09', '2024-03-11', '1 day', name) t ORDER BY name,t")


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            code = error_code(events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [tuple(e['fields'].get(key) for key in 'CMDHP') for e in events if e['tag'] == 'E']
            tags = [e['command'] for e in events if e['tag'] == 'C']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((sql, params, [] if code else fields, rows(events), tags, errors))

        for sql in statements():
            record(sql, query(client, sql))
        sql = "SELECT * FROM generate_series($1, timestamptz '2024-03-11', $2, $3)"
        events = client.named_parse(sql, 'series')
        assert not error_code(events), events
        events += client.named_describe('series')
        events += client.named_bind('series', values=(b'2024-03-09 12:00+00', b'1 day', b'America/New_York'))
        if not error_code(events):
            events += client.named_execute()
        client.sync()
        record(sql, events)
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-zoned-series-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
            with closing(NamedClient(server.port)) as client:
                infinite = "generate_series(timestamptz 'epoch', 'infinity', '1 hour', 'UTC')"
                assert error_code(query(client, f'SELECT {infinite} LIMIT 1 OFFSET 10000')) == '54000'
                assert error_code(query(client, f'SELECT count(*) FROM {infinite}')) == '54000'
                assert error_code(query(client, "SELECT generate_series(1, 3, 1, 'UTC')")) == '42883'
        finally:
            server.kill()
        differences = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not differences, (len(differences), differences[:8])
        print(len(actual), 'zoned series and arithmetic observations matched PostgreSQL')
