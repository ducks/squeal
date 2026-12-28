"""Compare expression statistics targets with PostgreSQL."""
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

        if not restart:
            check("CREATE TABLE sites (id int,n int)")
            check("CREATE INDEX trans ON sites (id,(id+2)) INCLUDE (n)")
            check("ALTER INDEX trans ALTER COLUMN 1 SET STATISTICS 900","0A000")
            check("ALTER INDEX trans ALTER COLUMN 2 SET STATISTICS 900")
            check("ALTER INDEX trans ALTER COLUMN 3 SET STATISTICS 900","0A000")
            check("ALTER INDEX trans ALTER COLUMN 4 SET STATISTICS 900","42703")
            check("INSERT INTO sites VALUES(4,1)")
            check("INSERT INTO sites VALUES(2147483647,2)", "22003")
        details = ("SELECT attname,attnum,attstattarget,atttypid FROM pg_attribute "
                   "WHERE attrelid='trans'::regclass AND attnum>0 ORDER BY attnum")
        check(details)
        check("SELECT pg_get_indexdef('trans'::regclass)")
        if restart:
            check("ALTER INDEX trans ALTER COLUMN 2 SET STATISTICS -1")
            check(details)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-index-statistics-') as temp:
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
        print(len(expected), 'index statistics observations matched PostgreSQL')


if __name__ == '__main__':
    main()
