"""Check executable range predicates and their plans against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import re
import tempfile
import time

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def cases():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
    section = source.read_text().split('-- Test support functions')[1].split(
        '-- test a custom range type')[0]
    plans = re.findall(r'^explain [^;]+;', section, re.MULTILINE)
    assert len(plans) == 13
    for timezone, style in [('America/Los_Angeles', 'Postgres, MDY'), ('UTC', 'ISO, MDY')]:
        yield f"SET TIME ZONE '{timezone}'"
        yield f"SET DateStyle = '{style}'"
        for sql in plans:
            yield sql
            yield sql.split('\n', 1)[1]
    for expr in (
            "daterange('2015-03-01', '2017-01-01', '(]') @> current_date",
            "current_date <@ daterange('2001-02-03','2001-02-03','()')",
            "clock_timestamp() <@ tstzrange(null, '2004-02-19', '(]')",
            "tstzrange('2003-02-10', '2004-02-19', '(]') @> clock_timestamp()",
            "now() <@ tstzrange(null, '2004-02-19', '(]')",
            "tstzrange('2004-02-19', null) @> now()"):
        yield 'EXPLAIN (VERBOSE, COSTS OFF) SELECT ' + expr
        yield 'SELECT ' + expr
    yield "SELECT NULL::date <@ daterange(NULL,NULL), NULL::timestamptz <@ tstzrange('2000-01-01',NULL)"
    yield "SELECT now() <@ tstzrange(now(), NULL), current_date <@ daterange(current_date, NULL)"


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for sql in cases():
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            results.append((sql, frames(events)))

        def clocks():
            events = query(client, 'SELECT now(), clock_timestamp()')
            return next(e['value_hex'] for e in events if e['tag'] == 'D')

        query(client, 'BEGIN')
        before = clocks()
        time.sleep(0.03)
        after = clocks()
        assert before[0] == after[0] and before[1] != after[1]
        query(client, 'ROLLBACK')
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
            print(a[0].replace('\n', ' '), a[1], b[1])
        assert not errors, len(errors)
        print(len(actual), 'range plan and execution statements plus clock checks matched PostgreSQL')
