"""Compare symbolic age, elapsed subtraction and interval rendering."""
from pathlib import Path
import re
import tempfile

from storage import ROOT, Server
from timestamp_fields import observe
from transaction_timeout_reference import reference


def cases():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamp.sql'
    probes = re.findall(r"^select (?:d1 - timestamp|timestamp '[^']+' - timestamp|age\(timestamp)[^;]*;",
                        source.read_text(), re.IGNORECASE | re.MULTILINE)
    assert len(probes) == 16, probes
    yield 'CREATE TABLE timestamp_tbl (d1 timestamp(2) without time zone)'
    yield """INSERT INTO timestamp_tbl VALUES (NULL), ('-infinity'), ('infinity'), ('epoch'),
        ('1997-01-02'), ('1997-01-01 00:00:01.02'), ('1997-02-10 17:32:01.4'),
        ('1902-01-01'), ('2038-01-01'), ('2040-02-29')"""
    for style in ('postgres', 'postgres_verbose', 'iso_8601'):
        yield f"SET IntervalStyle = '{style}'"
        yield from probes
        for early, late in [
                ('4714-11-24 BC', '294276-12-31 23:59:59.999999'),
                ('0001-12-31 23:59:59.999999 BC', '0001-01-01'),
                ('1999-01-31 22:46:05.18', '1999-03-01 01:02:00.000001'),
                ('2000-02-29 14:00:00', '2001-02-28 13:59:59.999999'),
                ('2001-02-28', '2004-03-01'), ('epoch', 'epoch'),
                ('2000-01-01', '2001-02-02 01:01:01'),
                ('1999-12-31', 'infinity'), ('-infinity', '2000-01-01')]:
            a, b = f"timestamp '{early}'", f"timestamp '{late}'"
            yield f'SELECT age({b}, {a}), age({a}, {b})'
            yield f'SELECT {b} - {a}, {a} - {b}'
        yield "SELECT age(NULL::timestamp), age(timestamp 'epoch', NULL::timestamp)"
        yield "SELECT age(d1, timestamp '1997-01-02') FROM timestamp_tbl ORDER BY d1"
        yield "SELECT interval '-1 year 1 mon -1 day 00:00:00.000001', interval '1 day -00:00:01'"
        yield "SELECT timestamp '1999-12-23 19:59:04.224192' - timestamp '294276-12-31 23:59:59'"
        yield "SELECT timestamp '1999-12-23 19:59:04.224191' - timestamp '294276-12-31 23:59:59'"
    yield 'BEGIN'
    for zone in ('UTC', 'America/Los_Angeles'):
        yield f"SET LOCAL TIME ZONE '{zone}'"
        yield """SELECT age(current_date::timestamp),
            extract(epoch from age(timestamp '2000-01-01')) =
            extract(epoch from age(current_date::timestamp, timestamp '2000-01-01'))"""
    yield 'ROLLBACK'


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
        print(len(sql), 'timestamp age and difference statements matched PostgreSQL')
