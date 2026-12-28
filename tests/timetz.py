"""Compare offset-preserving clocks, extraction, wire encoding and persistence."""
from contextlib import closing
from pathlib import Path
import re
import struct
import tempfile

from copy_cases import error_code
from search_path_reference import NamedClient
from storage import ROOT, Server
from time_input import observe
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timetz.sql'
    sql = re.sub(r'--[^\n]*', '', source.read_text().split('BEGIN;')[0])
    cases = [s.strip() for s in sql.split(';') if s.strip()]
    assert len(cases) == 50, len(cases)
    yield "SET TimeZone TO 'UTC'"
    yield from cases
    for value in ['00:00:00.999999+00:01', '13:30:25.575401-04:30', '24:00:00-15:59:59',
                  '00:00:00.1+15:59:59', '12:34+05:45', '12:34+00:30', '13:30:25-00:15:02']:
        for field in ['epoch', 'timezone', 'timezone_hour', 'timezone_minute']:
            yield f"SELECT EXTRACT({field} FROM timetz '{value}'), date_part('{field}', timetz '{value}')"
    for value in ['00:00', '00:01+16', '13:20-16:30', '02:03Z', '09:51pm ET', '01:00 CST',
                  '2003-03-07 01:00 America/Los_Angeles', '2003-07-07 01:00 America/Los_Angeles',
                  '2025-03-09 02:30 America/New_York', '2025-11-02 01:30 America/New_York']:
        yield f"SELECT timetz '{value}'"
    yield "SELECT '00:00+02'::timetz < '00:00+01', '00:00+00'::timetz = '01:00+01'"
    yield "SELECT timetz '22:45+01' > '23:45+02', timetz '22:45+01' < '23:45+02'"
    yield "SELECT timetz '00:00+10' < '01:00-10', timetz '24:00+00' > '00:00+00'"
    yield "SELECT timetz_in('23:59:59.995 PDT',1266,2), timetz_in(NULL,1266,-1)"
    yield "SELECT TIME(3) WITH TIME ZONE '01:23:45.1235+03', '12:34:56.5 UTC'::timetz(0)"
    yield "SELECT NULL::timetz, date_part('epoch', NULL::timetz), EXTRACT(epoch FROM NULL::timetz)"
    yield "INSERT INTO timetz_tbl VALUES (timetz '23:59:59.995+03'), (NULL), ('14:36:39-05')"
    yield "SELECT f1, f1::timetz(1), f1::text FROM timetz_tbl ORDER BY f1"
    yield "SELECT f1 FROM timetz_tbl WHERE f1 > timetz '01:00:00.001-07' ORDER BY f1 DESC"


def wire(port):
    observed = []
    with closing(NamedClient(port)) as client:
        for value, fmt in [(b'01:23:45.6789-04', 0), (struct.pack('!qi', 86_400_000_000, -3600), 1),
                           (struct.pack('!qi', 430_999, 25652), 1), (None, 1)]:
            for events in [client.parse('SELECT $1::timetz, $1::timetz(2)', [1266]), client.describe('S'),
                           client.bind([value], [fmt], [1]), client.describe('P'), client.execute()]:
                assert not error_code(events), events
                observed.extend(e['body_hex'] for e in events)
            client.sync()
        for micros, west in [(-1, 0), (86_400_000_001, 0), (0, -57_600), (0, 57_600), (0, -2**31)]:
            assert not error_code(client.parse('SELECT $1', [1266]))
            events = client.bind([struct.pack('!qi', micros, west)], [1], [1])
            assert error_code(events) in ('22008', '22009'), events
            observed.extend((e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'E')
            client.sync()
    return observed


def main():
    queries = list(statements())
    with tempfile.TemporaryDirectory(prefix='squeal-timetz-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port, queries)
            protocol = wire(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, queries)
            differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not differences, differences
            assert wire(db.port) == protocol
        finally:
            db.kill()
        db = Server(base / 'native', base)
        try:
            assert observe(db.port, queries[-2:]) == expected[-2:]
        finally:
            db.kill()
        print(len(expected), 'timetz comparisons, nine wire conversations and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
