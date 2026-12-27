"""Probe time extraction against PostgreSQL 18.7."""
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

        for value in ['00:00:00', '13:30:25.575401', '23:59:59.999999', '24:00:00']:
            for field in ['microsecond','millisecond','second','minute','hour','epoch']:
                check(f"SELECT EXTRACT({field} FROM time '{value}')")
                check(f"SELECT date_part('{field}', time '{value}')")
        for field,code in [('day','0A000'), ('fortnight','22023'), ('timezone','0A000')]:
            check(f"SELECT EXTRACT({field} FROM time '01:02')",code)
        check("SELECT EXTRACT('s' FROM time '12:00')")
        check("SELECT date_part('HOUR', NULL::time)")
        check("SELECT date_part(NULL,time '12:00')")
        check("SELECT time '12:00' + time '01:00'",'42725')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-time-extract-') as temp:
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
        print(len(expected), 'time extraction observations matched PostgreSQL')


if __name__ == '__main__':
    main()
