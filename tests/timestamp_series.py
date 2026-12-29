"""Compare bounded timestamp series with the pinned PostgreSQL server."""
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
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamp.sql'
    block = source.read_text().split('-- generate_series for timestamp')[1].split('-- test arithmetic')[0]
    selected = re.findall(r'^select\b[^;]*;', block, re.I | re.M)
    assert len(selected) == 5
    yield from selected
    yield "SET DateStyle='ISO, MDY'"
    yield "SET TimeZone='America/Los_Angeles'"
    for start, stop, step in [
        ('2024-01-31', '2024-05-31', '1 month'),
        ('2024-04-30', '2023-11-30', '-1 month'),
        ('2000-02-29', '2004-03-01', '1 year'),
        ('2020-02-27 17:00', '2020-03-02', '1 day 2 hours'),
        ('2020-12-30 18:00', '2021-05-01', '1 month 2 days 08:30'),
        ('0001-12-30 BC', '0001-01-02', '1 day'),
        ('2024-03-10 01:30', '2024-03-10 04:30', '1 hour'),
        ('2000-01-01 00:00:00.000003', '1999-12-31 23:59:59.999999', '-1 us'),
        ('2000-01-01', '2000-01-03', '-1d'),
        ('2000-01-01', '2000-01-03', '1 month -30 days'),
        ('294276-12-31', '294276-12-31', '1 day'),
        ('4714-11-24 BC', '4714-11-24 BC', '-1 day'),
    ]:
        yield f"SELECT * FROM generate_series(timestamp '{start}',timestamp '{stop}',interval '{step}')"
    yield "SELECT generate_series(timestamp '2001-01-01',timestamp '-infinity','-1 year') AS y LIMIT 3 OFFSET 1"
    yield "SELECT generate_series(timestamp 'infinity', timestamp 'infinity', interval '1 hour') LIMIT 2"
    yield "SELECT generate_series(timestamp 'epoch',timestamp 'epoch',interval '0') LIMIT 0"
    yield "SELECT * FROM generate_series(NULL::timestamp, timestamp 'epoch', interval '0')"
    yield "SELECT * FROM generate_series(timestamp 'epoch', timestamp 'epoch', NULL)"
    yield "SELECT g.x FROM generate_series(timestamp '2020-01-01','2020-01-07','1 day') g(x) ORDER BY x DESC LIMIT 3"
    yield "SELECT t FROM generate_series(timestamp '2020-01-01','2020-01-12','1 day') t WHERE t > timestamp '2020-01-03' LIMIT 2 OFFSET 1"
    yield "SELECT t,s FROM generate_series(timestamp '2020-01-01','2020-01-02','1 day') t, generate_series(t,t,'1 day') s"


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            code = error_code(events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E']
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((sql, [] if code else fields, params, rows(events), code, errors))

        for sql in statements():
            record(sql, query(client, sql))
        sql = "SELECT * FROM generate_series($1, timestamp '2000-01-03', $2)"
        events = client.named_parse(sql, 'series')
        assert error_code(events) is None, events
        events += client.named_describe('series')
        events += client.named_bind('series', values=(b'2000-01-01', b'1 day'))
        events += client.named_execute()
        client.sync()
        record(sql, events)
        if native:
            infinite = "generate_series(timestamp '2000-01-01',timestamp 'infinity',interval '1 day')"
            for sql in [f'SELECT {infinite} OFFSET 9999', f'SELECT count(*) FROM {infinite}',
                        f'SELECT * FROM {infinite} ORDER BY 1 LIMIT 1',
                        f'SELECT * FROM {infinite} LIMIT 1 OFFSET 10000']:
                assert error_code(query(client, sql)) == '54000', sql
            events = query(client, f"SELECT t FROM {infinite} t WHERE t > timestamp '2000-01-02' LIMIT 1 OFFSET 1")
            assert rows(events) == [['2000-01-04 00:00:00']], events
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-series-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, True)
        finally:
            server.kill()
        differences = [(x,y) for x,y in zip(expected,actual,strict=True) if x != y]
        assert not differences, differences[:5]
        print(len(actual), 'timestamp series observations matched PostgreSQL')
