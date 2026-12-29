"""Compare timestamp fields and Julian rounding with PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def cases():
    timestamps = (
        '4714-11-24 BC', '0101-12-31 23:59:59.9 BC', '0001-12-31 12:00:00 BC',
        '0001-01-01 00:00:00.000001', '1969-12-31 23:59:59.999999', 'epoch',
        '1999-12-31 23:59:59.999999', '2000-01-01 12:00:00', '2000-01-02 12:00:00',
        '2000-02-29 03:04:05.123456', '2018-12-31 23:59:59.91', '2021-01-03',
        '294247-01-10 04:00:54.775806', '294247-01-10 04:00:54.775807',
        '294247-01-10 04:00:54.775808', '294270-12-31 12:01:01.123456', '294276-12-31 23:59:59.999999',
        'infinity', '-infinity',
    )
    yield 'CREATE TABLE timestamp_tbl (d1 timestamp(2) without time zone)'
    yield 'INSERT INTO timestamp_tbl VALUES (NULL), ' + ', '.join(
        f"('{stamp}')" for stamp in timestamps if not stamp.startswith('294276'))
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamp.sql'
    section = source.read_text().split('-- DATE_PART (timestamp_part)')[1].split(
        '-- test edge-case overflow in timestamp subtraction')[0]
    probes = re.findall(r'^SELECT [^;]+;', section, re.MULTILINE)
    assert len(probes) == 8
    yield from probes

    units = ('year month day hour minute second millisecond microsecond quarter decade '
             'century millennium isoyear week dow isodow doy julian epoch').split()
    for stamp in timestamps:
        yield 'SELECT ' + ', '.join(f"extract({u} from timestamp '{stamp}')" for u in units)
        yield 'SELECT ' + ', '.join(f"date_part('{u}', timestamp '{stamp}')" for u in units)
    for stamp in ('2001-09-09 01:46:40.135792', '-infinity'):
        for unit in ('timezone', 'timezone_h', 'timezone_minute', 'microsec', 'MS', 'JD',
                     'secs', 'd', 'millennia', 'us', 'qtr', 'today', 'unknown'):
            yield f"SELECT extract('{unit}' from timestamp '{stamp}')"
            yield f"SELECT date_part('{unit}', timestamp '{stamp}')"


def observe(port, sql):
    with closing(Client(port)) as client:
        for statement in sql:
            events = query(client, statement)
            if error_code(events):
                fields = next(e['fields'] for e in events if e['tag'] == 'E')
                yield tuple(fields.get(key) for key in 'CMDPH')
            else:
                columns = [(c['name'], c['oid'], c['length'], c['modifier'], c['format'])
                           for e in events if e['tag'] == 'T' for c in e['columns']]
                rows = [e['value_hex'] for e in events if e['tag'] == 'D']
                yield columns, rows


if __name__ == '__main__':
    sql = list(cases())
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = list(observe(pg.port, sql))
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = list(observe(server.port, sql))
        finally:
            server.kill()
        errors = [(s, a, b) for s, a, b in zip(sql, expected, actual, strict=True) if a != b]
        for statement, expected, actual in errors:
            print(statement, expected, actual)
        assert not errors, len(errors)
        print(len(sql), 'timestamp field statements matched PostgreSQL')
