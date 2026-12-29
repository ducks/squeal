"""Compare date extraction rows, wire types and diagnostics with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def cases():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/date.sql'
    literals = [line.split(';')[0] for line in path.read_text().splitlines()
                if line.startswith('SELECT EXTRACT(') and 'FROM DATE ' in line]
    assert len(literals) >= 65
    yield from literals

    fields = ('year month day quarter decade century millennium isoyear week dow '
              'isodow doy julian epoch').split()
    for date in ('4714-11-24 BC', '0101-12-31 BC', '0001-01-01 BC', '0001-01-01',
                 '1969-12-31', '1996-02-29', '2000-01-01', '2018-12-31',
                 '2021-01-03', '294276-12-31', '5874897-12-31', 'infinity', '-infinity'):
        yield 'SELECT ' + ', '.join(f"extract({f} from date '{date}')" for f in fields)
        yield 'SELECT ' + ', '.join(f"date_part('{f}', date '{date}')" for f in fields)
    for date in ('infinity', '2010-03-14'):
        for field in ('a' * 62 + '雪', 'Hr', 'mm', 'secs', 'millisecond', 'microseconds', 'timezone_hour',
                      'timezone_minute', 'timezone', 'MICROSEC', 'unknown', 'today',
                      'centuries', 'millennia', 'qtr', 'JD', 'decs', 'yr', 'mons', 'w'):
            yield f"SELECT extract('{field}' from date '{date}')"
            yield f"SELECT date_part('{field}', date '{date}')"
    yield "SELECT extract(epoch from NULL::date), date_part('year', NULL::date)"
    yield "CREATE TABLE days_to_check (dt date, unit text)"
    yield ("INSERT INTO days_to_check VALUES ('2021-01-01', 'isoyear'), "
           "('0001-12-31 BC', 'week'), ('infinity', 'epoch'), ('2000-04-01', NULL)")
    yield ("SELECT date_part(unit, dt), extract(epoch from dt), extract(week from dt) "
           "FROM days_to_check ORDER BY dt")


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for sql in cases():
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
        print(len(actual), 'date extraction statements matched PostgreSQL')
