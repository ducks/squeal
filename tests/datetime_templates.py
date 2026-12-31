"""Compare formatted temporal input, including SQLSTATE and diagnostic fields."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    yield "SET TIME ZONE 'America/Los_Angeles'"
    yield "SHOW TIME ZONE"
    source = ROOT / '.cache/core-reference/postgresql-18.7/src/test/regress/sql/horology.sql'
    sql = source.read_text().split('-- to_timestamp()')[1].split("-- to_char's TZ")[0]
    cases = re.findall(r'^SELECT .*?;', sql, re.M | re.S)
    assert len(cases) == 141
    yield from cases
    yield "SELECT to_date('2024001','YYYYDDD'),to_date('2020-53-7','IYYY-IW-ID')"
    yield "SELECT to_timestamp('2020 12 31 23:54:03.098+02:45','YYYY MM DD HH24:MI:SS.MSOF')"
    yield "SELECT to_timestamp(NULL,'YYYY'), to_date('1999',NULL)"
    yield "SELECT to_timestamp('2024-07-10 12:15 PDT','YYYY-MM-DD HH24:MI TZ')"
    yield "SELECT to_date('20200101','YYYYMMDD')"
    yield "SELECT to_date('2021-02-29','YYYY-MM-DD')"


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            errors = [tuple(e["fields"].get(k) for k in "CMDH") for e in events if e["tag"] == "E"]
            results.append((sql, rows(events), errors))
    return results


def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(root / "native", root)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        failures = [(a[0], a[1:], b[1:]) for a, b in zip(expected, actual, strict=True) if a != b]
        for failure in failures:
            print(failure)
        assert not failures, len(failures)
        print(len(actual), 'date and timestamp template checks matched PostgreSQL')


if __name__ == '__main__':
    main()
