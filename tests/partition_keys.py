"""Compare partition keys with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE metrics (id int, label text) PARTITION BY RANGE (id,label)")
        check("SELECT relkind FROM pg_class WHERE relname='metrics'")
        check("SELECT * FROM metrics")
        check("INSERT INTO metrics VALUES (1,'a')", '23514')
        check("BEGIN")
        check("DROP TABLE metrics")
        check("ROLLBACK")
        check("SELECT relkind FROM pg_class WHERE relname='metrics'")
        check("DROP TABLE metrics")
        check("CREATE TABLE metrics (id int) PARTITION BY RANGE (bad)", '42703')
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'partition keys observations matched PostgreSQL')


if __name__ == '__main__':
    main()
