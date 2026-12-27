"""Compare time input and storage with the PostgreSQL time regression."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/time.sql'
    sql = re.sub(r'--[^\n]*', '', source.read_text().split('-- TIME simple math')[0])
    cases = [s.strip() for s in sql.split(';') if s.strip()]
    assert len(cases) == 30, len(cases)
    yield from cases
    for clock in ['00:00:00.0000005', '00:00:00.0000015', '00:00:00.0000025',
                  '24:00:00.0000005', '24:00:00.0000006', '11:59:60.1', '23:30:61',
                  '12:30PM', '12:00 AM', '02:03 PM PST', '0:15', '123456', '1230', '12:30.5',
                  '09:30+05:30', '09:30+16', '23:00Z', '23:00:00 UTC', '23:00:00 America/Unknown',
                  '2025-02-30 02:03 UTC', '2021-01-01 01:23 Asia/Tokyo',
                  '01:23 Europe/London', '2021-01-01 01:23 Europe/London', '01:23 Etc/GMT+5']:
        yield f"SELECT TIME '{clock}'"
    for p in range(7):
        yield f"SELECT TIME({p}) '23:59:59.999999', '00:00:00.555555'::time({p}) without time zone"
    yield "CREATE TABLE times (a time, b time(2) without time zone)"
    yield "INSERT INTO times VALUES (TIME(3) '00:00:00.123', TIME '00:00:00.125'), (NULL, NULL)"
    yield "INSERT INTO times VALUES ('01:23:45.6789', '23:59:59.995')"
    yield "SELECT b, b < '00:00:00.131', b > time '00:00:00.129' FROM times ORDER BY b"
    yield "SELECT a, b, a::time(0), b::time, b::text FROM times ORDER BY b"


def observe(port, queries):
    records = []
    with closing(NamedClient(port)) as client:
        for sql in queries:
            events = query(client, sql)
            errors = [tuple(e['fields'].get(k) for k in 'CMDHP') for e in events if e['tag'] == 'E']
            fields = [(col['name'], col['oid'], col['length'], col['modifier'])
                      for e in events if e['tag'] == 'T' for col in e['columns']]
            records.append((sql, fields if not errors else [], rows(events), errors))
    return records


def main():
    queries = list(statements())
    with tempfile.TemporaryDirectory(prefix='squeal-time-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port, queries)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, queries)
        finally:
            db.kill()
        differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        db = Server(base / 'native', base)
        try:
            assert observe(db.port, queries[-2:]) == expected[-2:]
        finally:
            db.kill()
        print(len(expected), 'time comparisons and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
