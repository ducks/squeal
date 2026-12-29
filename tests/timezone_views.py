"""Compare time zone and abbreviation views with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SET TIME ZONE 'America/Los_Angeles'")
        check("SELECT count(distinct v) FROM (VALUES ('1 day'::interval), ('24 hours'::interval), ('1 hour'::interval)) t(v)")
        check("SELECT count(distinct utc_offset) FROM pg_timezone_names")
        for offset in range(0,600,50):
            check(f"SELECT * FROM pg_timezone_names ORDER BY name LIMIT 50 OFFSET {offset}")
        for mode in ('Default','Australia','India'):
            check(f"SET timezone_abbreviations = '{mode}'")
            check("SHOW timezone_abbreviations")
            check("SELECT timetz '12:00 CST', timetz '03:00 IST'")
            for offset in range(0,300,50):
                check(f"SELECT * FROM pg_timezone_abbrevs ORDER BY abbrev LIMIT 50 OFFSET {offset}")
        check("RESET timezone_abbreviations")
        check("SET intervalstyle = 'postgres_verbose'")
        check("SELECT * FROM pg_timezone_abbrevs WHERE abbrev='LMT'")
        check("SET TIME ZONE 'UTC'")
        check("SELECT count(*) FROM pg_timezone_abbrevs WHERE abbrev='LMT'")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-timezone-views-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'timezone views observations matched PostgreSQL')


if __name__ == '__main__':
    main()
