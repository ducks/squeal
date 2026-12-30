"""Compare PostgreSQL local fields, signed zone offsets, epochs and infinities."""
from pathlib import Path
import re
import tempfile

from storage import ROOT, Server
from timestamp_fields import observe
from transaction_timeout_reference import reference


def fixture(script):
    yield "SET timezone TO 'America/Los_Angeles'"
    yield "SET datestyle TO 'Postgres, MDY'"
    yield next(line for line in script.splitlines() if line.startswith('CREATE TABLE TIMESTAMPTZ_TBL'))
    body = script.split('-- Special values')[1].split('SELECT d1 FROM TIMESTAMPTZ_TBL;')[0]
    for line in body.splitlines():
        if line.startswith(('INSERT INTO TIMESTAMPTZ_TBL', 'set datestyle', 'reset datestyle')):
            yield line
    yield "SET datestyle TO 'Postgres, MDY'"
    yield "SELECT d1 FROM TIMESTAMPTZ_TBL;"


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    script = source.read_text()
    yield from fixture(script)
    section = script.split('-- DATE_PART (timestamptz_part)')[1].split('-- TO_CHAR()')[0]
    selected = re.findall(r'^SELECT [^;]+;', section, re.MULTILINE)
    assert len(selected) == 11, selected
    yield from selected
    units = ('year month day week isoyear isodow dow doy quarter century decade millennium '
             'hour minute second millisecond microsecond timezone timezone_hour timezone_minute '
             'julian epoch').split()
    yield "SET datestyle TO 'ISO, MDY'"
    yield 'CREATE TABLE instants (stamp timestamptz)'
    timestamps = ('4714-11-24 00:00:00+00 BC', '0001-12-31 23:59:59.999999+00 BC',
                  '1900-12-31 23:59:59.123456+00', '1969-12-31 23:59:59.999999+00', 'epoch',
                  '1999-12-31 23:59:59.999999+00', '2024-03-10 09:59:59.999999+00',
                  '2024-03-10 10:00:00+00', '2024-11-03 08:30+00', '2024-11-03 09:30+00',
                  '294247-01-10 04:00:54.775807+00', '294276-12-31 23:59:59.999999+00',
                  'infinity', '-infinity')
    yield 'INSERT INTO instants VALUES (NULL), ' + ', '.join(f"('{s}')" for s in timestamps)
    for zone in ['UTC', 'America/Los_Angeles', 'Asia/Kathmandu', 'America/St_Johns', 'Europe/London']:
        yield f"SET timezone TO '{zone}'"
        yield 'SELECT ' + ', '.join(f"extract({u} from stamp)" for u in units) + ' FROM instants'
        yield 'SELECT ' + ', '.join(f"date_part('{u}', stamp)" for u in units) + ' FROM instants'
    for stamp in ['epoch', 'infinity', '-infinity']:
        for unit in ['timezone_h', 'timezone_m', 'JD', 'sec', 'MSEC', 'mm', 'today', 'unknown']:
            yield f"SELECT extract('{unit}' from timestamptz '{stamp}')"
            yield f"SELECT date_part('{unit}', timestamptz '{stamp}')"


def compare(statements, label):
    sql = list(statements)
    with tempfile.TemporaryDirectory(prefix='squeal-zoned-parts-') as tmp:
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
        for statement, a, b in errors:
            print(statement)
            if len(a) == len(b) == 2:
                for i, (left, right) in enumerate(zip(a[1], b[1])):
                    if left != right:
                        print(i, left, right)
                        break
            else:
                print(a, b)
        assert not errors, len(errors)
        print(len(sql), label, 'statements matched PostgreSQL')


if __name__ == '__main__':
    compare(statements(), 'zoned field')
