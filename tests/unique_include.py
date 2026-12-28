"""Compare uniqueness with included attributes with PostgreSQL."""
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
            check("CREATE TABLE readings (id int, b box, n int, v int)")
            check("INSERT INTO readings SELECT i,box('1,1,2,2'),i,i%2 FROM generate_series(1,30) i")
            check("CREATE UNIQUE INDEX bad ON readings(v) INCLUDE(id)", "23505")
            check("CREATE UNIQUE INDEX uq ON readings(id,v) INCLUDE(n,b)")
            check("INSERT INTO readings VALUES (2,NULL,NULL,0)", "23505")
            check("UPDATE readings SET n=2 WHERE id=1")
            check("UPDATE readings SET id=3 WHERE id=1","23505")
        check("SELECT pg_get_indexdef('uq'::regclass)")
        check("SELECT indnkeyatts,indnatts,indkey FROM pg_index WHERE indexrelid='uq'::regclass")
        check("SELECT * FROM readings WHERE id=1")
        check("INSERT INTO readings VALUES (2,NULL,NULL,0)", "23505")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-unique-include-') as temp:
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
        print(len(expected), 'unique INCLUDE observations matched PostgreSQL')


if __name__ == '__main__':
    main()
