"""Compare time and interval inputs and rendering against pinned PostgreSQL."""
from contextlib import closing
from pathlib import Path
import argparse
import tempfile

from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, state=None):
            events = query(client, sql)
            assert error_code(events) == state, (sql, events)
            fields = [(f['oid'], f['length']) for e in events if e['tag'] == 'T' for f in e['columns']]
            results.append((sql, rows(events), fields))

        for text in ['00:00', '10:11:12.123450', '23:59:60', '24:00:00', '1:02:03']:
            check(f"SELECT '{text}'::time, time_in('{text}',1083,-1)")
        check("SELECT time_in('23:59:59.9999',1083,3), time_in(NULL,1083,-1)")
        check("SELECT '25:00'::time", '22008')
        check("SELECT 'bad'::time", '22007')
        check("SELECT 'bad'::interval", '22007')
        for style in ('postgres', 'iso_8601'):
            check(f"SET intervalstyle = '{style}'")
            for text in ['0', '1 year 2 months 3 days 04:05:06.1200', '1 day -03:00',
                         '-1 year -2 mons 3 days -00:00:00.5', '1.5 days', '3 weeks',
                         '2 hours 45 minutes 1.4 seconds', '-25:30:01.01', '1 mon ago',
                         'P1Y2M3DT4H5M6.7S', 'PT0S', 'infinity', '-infinity']:
                check(f"SELECT '{text}'::interval, interval_in('{text}',1186,-1)")
            check("SELECT interval_in('-59.9999 seconds',1186,2147418115), interval_in(NULL,1186,-1)")
    return results


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--reference-only', action='store_true')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        if args.reference_only:
            for sql, data, fields in expected:
                print(sql, data)
        else:
            server = Server(base / 'store', base)
            try:
                actual = observe(server.port)
            finally:
                server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(len(actual), 'clock observations matched')
