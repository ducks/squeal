"""Probe time zone conversion against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            messages = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E' and code]
            results.append((sql, fields if code is None else [], rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("SET TIME ZONE 'UTC'")
        check("SELECT current_setting('TimeZone')")
        for value in ['00:01-07', '23:59:59.999999+03:30','24:00+00','11:59-04:30']:
            for zone in ["'UTC'","'UTC+10'","'UTC-04:30'","INTERVAL '-10:00'", "INTERVAL '03:30'", "current_setting('TimeZone')"]:
                check(f"SELECT timetz '{value}' AT TIME ZONE {zone}")
            check(f"SELECT timezone(timetz '{value}'), timetz '{value}' AT LOCAL")
        check("SELECT NULL::timetz AT LOCAL, timezone(NULL::text,timetz '01:00+02')")
        check("SELECT timetz '15:00-06' AT TIME ZONE interval '1 day'",'22023')
        check("CREATE TABLE zone_values (id integer, f timetz)")
        check("INSERT INTO zone_values VALUES (1, '03:04+01'), (2, '01:00-04')")
        check("CREATE VIEW zone_view AS SELECT id, f AS dat, timezone(f) AS func, "
              "f AT LOCAL AS a, f AT TIME ZONE INTERVAL '00:00' AS b, "
              "f AT TIME ZONE current_setting('TimeZone') AS tz FROM zone_values ORDER BY f")
        check("SELECT pg_get_viewdef('zone_view',true)")
        check("SELECT pg_get_viewdef('zone_values', true)")
        check("TABLE zone_view")
        check("TABLE zone_values ORDER BY id DESC LIMIT 1")
        check("CREATE VIEW shift_view AS SELECT f AT TIME ZONE INTERVAL '-03:30' AS shifted FROM zone_values")
        check("SELECT pg_get_viewdef('shift_view',true)")
        check("BEGIN")
        check("SET LOCAL IntervalStyle='postgres_verbose'")
        check("SELECT pg_get_viewdef('zone_view',true)")
        check("SELECT pg_get_viewdef('shift_view',true)")
        check("SET LOCAL TimeZone TO 'America/Los_Angeles'")
        check("TABLE zone_view")
        check("ROLLBACK")
        check("TABLE zone_view")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-time-zones-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'time zone conversion observations matched PostgreSQL')


if __name__ == '__main__':
    main()
