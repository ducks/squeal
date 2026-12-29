"""Probe date and time constructors and calendar periods on both servers."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/date.sql'
    relevant = [line for line in source.read_text().splitlines()
                if line.lower().startswith(('select date_trunc(', 'select make_date(', 'select make_time('))]
    assert len(relevant) == 20
    for zone, style in [('America/Los_Angeles', 'Postgres, MDY'), ('UTC', 'ISO, MDY')]:
        yield f"SET TimeZone='{zone}'"
        yield f"SET DateStyle='{style}'"
        yield from relevant
        for period in ['decades', 'cent', 'millennia']:
            for year in ['0001', '0011', '0100', '1001']:
                yield f"SELECT date_trunc('{period}', TIMESTAMP '{year}-12-31 23:59:59 BC')"
        yield "SELECT date_trunc('century', TIMESTAMPTZ '2001-01-01 04:00:00Z')"
        yield "SELECT date_trunc('mil', DATE 'infinity'), date_trunc('c', TIMESTAMP '-infinity')"
        yield "SELECT date_trunc('dec', make_date(1999,12,31))"
    yield 'SELECT make_date(NULL,2,1), make_time(0,0,NULL), date_trunc(NULL, NULL::date)'
    yield 'SELECT make_date(2000,2,29), make_date(-1,2,29), make_date(2024::smallint,1,1)'
    for fields in ['1900,2,29', '-4,2,29', '5874897,12,31', '5874898,1,1',
                   '-4714,11,24', '-4714,11,23', '2147483647,1,1']:
        yield f'SELECT make_date({fields})'
    for fields in ['24,0,0', '23,59,60', '23,59,59.9999999', '1,2,3.1234567', '0,0,0.0000005',
                   '0,0,-0.0000004', '0,0,-0.0000009', '24,0,1', '0,60,0', '-1,0,1',
                   "1,2,'NaN'::float8", "0,2,'Infinity'::float8"]:
        yield f'SELECT make_time({fields})'
    yield 'CREATE TABLE parts(y int, m int, d int, s float8)'
    yield 'INSERT INTO parts VALUES (2000,2,29,0.123456), (-44,3,15,59.5)'
    yield 'SELECT make_date(y,m,d), make_time(m,d,s) FROM parts ORDER BY y'


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E']
            results.append((sql, [] if code else fields, rows(events), code, errors))
        if native:
            assert error_code(query(client, "SELECT date_trunc('timezone', DATE '2020-01-01')")) == '0A000'
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-constructors-') as tmp:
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
        diff = [(x,y) for x,y in zip(expected,actual,strict=True) if x != y]
        assert not diff, (len(diff),diff[:10])
        print(len(actual), 'calendar constructor and truncation observations matched PostgreSQL')
