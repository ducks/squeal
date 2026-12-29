"""Compare unmodified timestamp.sql binning and constructor statements."""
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
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamp.sql'
    selected = [sql for sql in re.findall(r'^SELECT\b[^;]*;', source.read_text(), re.I | re.M)
                if re.search(r'\b(date_bin|date_trunc|make_timestamp)\(', sql, re.I)]
    assert len(selected) == 23, selected
    yield from selected
    yield "SET DateStyle='ISO, MDY'"
    for field in ['year', 'quarter', 'month', 'week', 'day', 'hour', 'minute', 'sec', 'ms', 'us']:
        yield f"SELECT date_trunc('{field}', TIMESTAMP '1999-01-01 23:59:59.123999')"
        yield f"SELECT date_trunc('{field}', TIMESTAMPTZ '2024-11-03 01:37:41.123999-07')"
    for stride in ['1d 2h 3m 4s', '1 day 10:30:00', '1ms 250us', '1.25 ms', '1.5 us',
                   '0.5 us', '2.5 us', 'infinity', '-infinity']:
        yield f"SELECT date_bin(interval '{stride}', timestamp '1999-12-31 23:59:59.999999', timestamp '2000-01-01')"
    yield "SELECT date_bin(interval '1 day', timestamp '2001-03-01', timestamp 'infinity')"
    yield "SELECT date_bin(interval '0', timestamp '-infinity', timestamp 'infinity')"
    yield "SELECT date_bin(NULL::interval, timestamp 'infinity', timestamp 'epoch')"
    yield "SELECT date_bin('10 min', timestamp 'epoch', timestamp '1970-01-01 00:05:00')"
    yield "SELECT interval '1.5001 us', interval '-1.5 us', interval '0.0015 ms'"
    yield "SELECT date_trunc('day', DATE '2020-01-01')"
    yield "SELECT date_trunc('month', TIMESTAMP '4714-11-24 BC')"
    yield "SELECT i, i * interval '1mon' FROM generate_series(-13,13) i"
    yield "SELECT interval '1 day 12:00' * 3, -2 * interval '3 months 2 days'"
    for fields in ['2000,2,29,23,59,59.9999999', '-44,2,30,0,0,0', '2025,1,1,24,0,0.2',
                   '294276,12,31,24,0,0', '-4714,11,23,24,0,0', '2025,1,1,NULL,0,0']:
        yield f'SELECT make_timestamp({fields})'


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E']
            results.append((sql, [] if code else fields, rows(events), code, errors))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-bins-') as tmp:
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
        print(len(actual), 'timestamp bin and constructor observations matched PostgreSQL')
