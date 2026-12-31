"""Check temporal arithmetic, overlap truth values and DST against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            columns = [(c['name'], c['oid']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events), code))

        check("SET TIME ZONE 'UTC-2'")
        check("SHOW TimeZone")
        check("SELECT date '2014-05-01' + time '24:00', time '08:45' + date '2012-02-29', "
              "date '2013-01-01' - time '00:00:00.000001'")
        check("SELECT timestamptz(date '2022-04-01', time '11:00'), "
              "date '2021-11-30' + timetz '16:00-05'")
        check("SELECT date '2000-03-01' - timetz '08:00+02'", '42883')
        check("SELECT time '22:01'::interval, timetz '14:53+03'::time, "
              "timestamp '2003-11-01 20:04:33.8'::time, interval '- 5 minutes'")
        for left in ["time '07:00', time '09:00'", "time '09:00', interval '-2 hours'",
                     "NULL::time, time '09:00'", "time '09:00', NULL::interval",
                     "NULL::time, NULL::time", "time '08:00', time '08:00'"]:
            for right in ["time '09:00', time '11:00'", "time '08:00', NULL::time",
                          "time '08:00', time '08:00'", "time '10:00', time '06:00'"]:
                check(f"SELECT ({left}) OVERLAPS ({right}), ({right}) OVERLAPS ({left})")
        check("SELECT (time '23:50', interval '20 minutes') OVERLAPS "
              "(time '00:00', time '00:05')")
        check("SELECT (date '2000-02-29', date '2000-03-05') OVERLAPS "
              "(date '2000-02-28', interval '2 days')")
        check("SET TIME ZONE 'CST7CDT,M4.1.0,M10.5.0'")
        for start in ['2021-04-03', '2021-10-30']:
            check(f"SELECT timestamptz '{start} 12:00' + interval '1 day', "
                  f"timestamptz '{start} 12:00' + interval '24 hours'")
        check("RESET TIME ZONE")
        check("SELECT timestamptz '2014-05-30 19:00+03'")
    return results


def main():
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        native = Server(base / 'native', base)
        try:
            actual = observe(native.port)
        finally:
            native.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'temporal observations matched PostgreSQL')


if __name__ == '__main__':
    main()
