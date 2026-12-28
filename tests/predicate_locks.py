"""Compare predicate locks with PostgreSQL."""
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

        check("CREATE TABLE target(n int)")
        check("INSERT INTO target VALUES(2),(3)")
        check("SELECT pg_backend_pid() > 0")
        probe = ("SELECT locktype,mode,relation::regclass,page,tuple FROM pg_locks "
                 "WHERE pid=pg_backend_pid() AND mode='SIReadLock' ORDER BY tuple")
        check("BEGIN ISOLATION LEVEL SERIALIZABLE")
        check("SELECT * FROM target WHERE ctid='(0,1)'")
        check(probe)
        check("SELECT * FROM target WHERE ctid='(0,1)'")
        check(probe)
        check("SELECT * FROM target WHERE ctid='(0,2)'")
        check(probe)
        check("ROLLBACK")
        check(probe)
        check("BEGIN")
        check("SELECT * FROM target WHERE ctid='(0,2)'")
        check(probe)
        check("COMMIT")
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
        print(len(expected), 'predicate locks observations matched PostgreSQL')


if __name__ == '__main__':
    main()
