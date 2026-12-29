"""Compare temporary heap truncation with PostgreSQL."""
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
            check("CREATE TEMP TABLE logs (id int NOT NULL,v text) WITH (vacuum_truncate=false)")
            for enabled in [False,True]:
                if enabled:
                    check("ALTER TABLE logs RESET (vacuum_truncate)")
                check("INSERT INTO logs VALUES (1,'first'),(NULL,'bad')","23502")
                check("SELECT count(*) FROM logs")
                check("SELECT pg_relation_size('logs')")
                check("VACUUM (FREEZE, DISABLE_PAGE_SKIPPING) logs")
                check("SELECT pg_relation_size('logs')")
            check("INSERT INTO logs VALUES (2,'ok')")
            check("SELECT ctid,id FROM logs")
        else:
            check("SELECT count(*) FROM logs","42P01")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-vacuum-truncate-') as temp:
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
        print(len(expected), 'vacuum truncate observations matched PostgreSQL')


if __name__ == '__main__':
    main()
