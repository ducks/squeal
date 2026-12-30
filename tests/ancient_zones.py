"""Check timestamptz bounds after applying the local zone displacement."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    block = source.read_text().split('-- Check behavior at the boundaries')[1]
    upstream = [line for line in block.split('-- Demonstrate functions')[0].splitlines()
                if line.startswith('SELECT ')]
    assert len(upstream) == 8
    yield "SET timezone TO 'America/Los_Angeles'"
    yield "SET datestyle TO 'Postgres, MDY'"
    yield from upstream
    yield "SET datestyle TO 'ISO, MDY'"
    yield "CREATE TABLE boundary_instants (id int, stamp timestamptz)"
    for i, stamp in enumerate(['4714-11-24 00:00:00+00 BC', '4714-11-23 16:00:00-08 BC',
                               '4714-11-23 16:07:02 America/Los_Angeles BC',
                               '4714-11-23 16:07:02.000001 LMT BC', '4714-11-23 16:07:02 BC',
                               '4714-11-24 05:30:00+05:30 BC', '4714-11-23 15:59:59.999999-08 BC',
                               '4714-11-23 16:07:01.999999 BC', '4714-11-24 00:00:00+01 BC',
                               '4714-11-22 24:00:00-08 BC', '4714-11-23 24:00:00+00 BC',
                               '294277-01-01 00:00:00+01', '294277-01-01 01:00:00+01']):
        yield f"INSERT INTO boundary_instants VALUES ({i}, '{stamp}')"
    yield "SET datestyle TO 'Postgres, MDY'"
    yield 'SELECT stamp::text, stamp::text::timestamptz = stamp FROM boundary_instants ORDER BY id'
    yield "SET datestyle TO 'ISO, MDY'"
    yield "SELECT date '4714-11-23 BC'"
    yield "SELECT timestamp '4714-11-23 16:00:00-08 BC'"
    yield "SELECT timestamp '4714-11-24 00:00:00 BC'"
    for zone in ['UTC', 'America/Los_Angeles', 'Europe/London', 'Asia/Kathmandu']:
        yield f"SET timezone TO '{zone}'"
        yield 'SELECT id, stamp FROM boundary_instants ORDER BY id'
        yield 'SELECT stamp::text::timestamptz = stamp FROM boundary_instants ORDER BY id'
        yield "SELECT timestamptz '4714-11-24 00:00:00.000001+00 BC'"
    yield "SET timezone TO 'UTC'"
    yield "SELECT stamp AT TIME ZONE 'UTC' FROM boundary_instants ORDER BY id"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-ancient-zones-') as tmp:
        base = Path(tmp)
        queries = list(statements())
        pg = reference(base)
        try:
            expected = list(observe(pg.port, queries))
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = list(observe(server.port, queries))
        finally:
            server.kill()
        differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in differences:
            print(a[0], a[1:], b[1:])
        assert not differences, len(differences)
        print(len(actual), 'timestamp boundary observations matched PostgreSQL')
