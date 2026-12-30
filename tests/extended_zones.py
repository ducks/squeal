"""Compare extended civil years and historical session-zone abbreviations."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    text = source.read_text()
    block = text.split('-- Daylight saving time for timestamps beyond')[1]
    upstream = [line for line in block.split('-- Test non-error-throwing API')[0].splitlines()
                if line.startswith(('SELECT ', 'SET ', 'RESET '))]
    assert len(upstream) == 17
    yield "SET timezone TO 'America/Los_Angeles'"
    yield "SET datestyle TO 'Postgres, MDY'"
    yield from upstream
    yield "SET timezone TO 'America/Los_Angeles'"
    start = text.index('CREATE TABLE TIMESTAMPTZ_TST')
    long_years = text[start:].split('-- test timestamptz constructors')[0]
    start = text.index("SET TimeZone to 'Europe/Moscow';")
    moscow = text[start:].split('RESET TimeZone;')[0]
    for section, count in [(long_years, 9), (moscow, 13)]:
        queries = [line for line in section.splitlines() if line.endswith(';') and not line.startswith('--')]
        assert len(queries) == count
        yield from queries
    yield "RESET TimeZone;"
    yield "SET datestyle TO 'ISO, MDY'"
    yield "SET timezone TO 'UTC'"
    yield "SELECT timestamptz '11199-01-01 00:00:00Z'"
    yield "SELECT timestamptz '294276-12-31 23:59:59.999999+00'"
    yield "SELECT timestamptz '294277-01-01 00:00:00+00'"
    yield "CREATE TABLE instants(id int, stamp timestamptz)"
    for i, stamp in enumerate(['2800-01-01', '9999-12-31', '10000-01-01', '205000-01-10',
                               '205000-07-10', '294276-12-31 23:59:59.999999']):
        if ' ' not in stamp:
            stamp += ' 00:00:00'
        yield f"INSERT INTO instants VALUES ({i}, '{stamp}+00')"
    for zone in ['Europe/Helsinki', 'America/Los_Angeles', 'Australia/Sydney', 'Asia/Kathmandu']:
        yield f"SET timezone TO '{zone}'"
        yield "SHOW TimeZone"
        yield "SELECT stamp FROM instants ORDER BY id"
        yield "SELECT timestamp '205000-07-10 17:32:01' AT LOCAL AT TIME ZONE 'UTC'"
        yield f"SELECT timestamptz '205000-01-10 17:32:01 UTC' AT TIME ZONE '{zone}'"
    yield "BEGIN"
    yield "SET LOCAL TimeZone TO 'Europe/Paris'"
    yield "SELECT timestamp '2024-03-31 02:30:00' AT LOCAL AT TIME ZONE 'UTC'"
    yield "SELECT timestamp '2024-10-27 02:30:00' AT LOCAL AT TIME ZONE 'UTC'"
    yield "ROLLBACK"
    yield "SHOW timezone"
    yield "SET timezone TO 'America/Montevideo'"
    yield "SELECT timestamp '2020-07-01' AT TIME ZONE 'MMT'"
    yield "SELECT timestamptz '2020-07-01 00:00 UTC' AT TIME ZONE 'MMT'"
    yield "SET timezone TO 'Europe/London'"
    yield "SELECT timetz '2024-06-01 13:00', timetz '2024-01-01 13:00'"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-extended-zones-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        restart = ["SET timezone TO 'Europe/Helsinki'", "SELECT stamp FROM instants ORDER BY id"]
        pg = reference(base)
        try:
            expected = list(observe(pg.port, queries + restart))
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = list(observe(server.port, queries))
        finally:
            server.kill()
        server = Server(base / 'native', base)
        try:
            actual.extend(observe(server.port, restart))
        finally:
            server.kill()
        differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in differences:
            print(a[0], a[1:], b[1:])
        assert not differences, len(differences)
        print(len(actual), 'extended zone observations matched PostgreSQL with native restart')
