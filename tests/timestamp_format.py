"""Compare typed timestamp pictures and Roman interval months against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamp.sql'
    script = source.read_text()
    body = script.split('-- TO_CHAR()')[1].split('-- timestamp numeric fields')[0]
    pictures = [s.strip() for s in body.split(';') if s.strip()]
    assert len(pictures) == 13
    yield next(line for line in script.splitlines() if line.startswith('CREATE TABLE TIMESTAMP_TBL'))
    setup = script.split('-- Special values')[1].split('SELECT d1 FROM TIMESTAMP_TBL;')[0]
    for line in setup.splitlines():
        if line.startswith(('INSERT INTO TIMESTAMP_TBL', 'set datestyle', 'reset datestyle')):
            yield line
    yield 'SELECT count(*) FROM timestamp_tbl'
    yield from pictures
    yield 'DROP TABLE timestamp_tbl'
    yield 'CREATE TABLE timestamp_tbl(d1 timestamp)'
    values = [
        '4714-11-24 BC', '0097-03-21 BC', '0001-01-01 BC', '0001-01-01',
        '0097-02-16', '1000-04-13', '1899-12-31', '1900-01-01', '1997-02-10 17:32:01',
        '1999-12-31 23:59:59.999999', '2000-01-01', '2000-02-29 12:34:56.000001',
        '2015-12-31', '2016-01-01', '2019-12-30', '2021-01-03', '2021-01-04',
        '2001-09-22 12:00:00', '12345-01-01', '294276-12-31 23:59:59.999999',
        'infinity', '-infinity',
    ]
    yield 'INSERT INTO timestamp_tbl VALUES ' + ','.join(f"('{v}')" for v in values)
    yield from pictures[:11]
    for mask in ['YYYY-MM-DD"T"HH24:MI:SS.US', 'W WTH FMW Dth DDth DDDth CCth',
                 'TMMonth TMDAY TMday fmday fmmonth ff6 FMFF4 FMUS FMMS',
                 'FXYYYY HH24 SSSSS TZ TZH TZM OF FMTZH FMTZM FMOF', 'yyyy-iyyy-IW-IDDDD',
                 'Y,YYYTH HH12th FMMI FMSS QTH', '"你好" λ "Day" FMDay',
                 '""', '']:
        yield f"SELECT to_char(d1,'{mask}') FROM timestamp_tbl"
    yield "SELECT to_char(NULL::timestamp,'YYYY'), to_char(timestamp '2000-01-01',NULL)"
    yield "SELECT to_char(interval '-24 months','FMRM'),to_char(interval '23 months','fmrm')"
    yield ("SELECT to_char(t,m) FROM (VALUES (timestamp '2018-01-01','IYYY-IW-ID'),"
           "(timestamp '2000-02-29','YYYY-MM-DD')) v(t,m)")
    yield "SELECT to_char(timestamp(2) '2024-01-01 00:00:00.125','MS US FF1 FF2 FF3 FF4 FF5 FF6')"


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            # The original setup deliberately includes invalid date and zone inputs.
            if code:
                assert sql.startswith('INSERT INTO TIMESTAMP_TBL'), (sql, events[:2])
            results.append((sql, code or frames(events)))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
            with closing(Client(server.port)) as client:
                assert error_code(query(client, "SELECT to_char(interval '1 day','YYYY')")) == '0A000'
                sql = "SELECT to_char(timestamp '2000-01-01',repeat('DAY',120000))"
                assert error_code(query(client, sql)) == '54000'
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'timestamp formatting checks matched PostgreSQL and Squeal limits passed')
