"""Compare session and transaction advisory locks with PostgreSQL."""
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

        locks = ("SELECT classid,objid,objsubid,mode,granted FROM pg_locks "
                 "WHERE locktype='advisory' AND database = "
                 "(SELECT oid FROM pg_database WHERE datname=current_database()) "
                 "ORDER BY classid,objid,objsubid,mode")
        check("SELECT current_database() IS NOT NULL AS active")
        check("SELECT pg_advisory_lock(10), pg_advisory_lock(10), pg_advisory_lock_shared(0,10)")
        with closing(NamedClient(port)) as other:
            def peer(sql):
                record(sql, query(other, sql))
            peer("SELECT pg_try_advisory_lock_shared(10), pg_try_advisory_lock_shared(0,10)")
            check("SELECT pg_advisory_unlock(10)")
            peer("SELECT pg_try_advisory_lock(10)")
            check("SELECT pg_advisory_unlock(10)")
            peer("SELECT pg_try_advisory_lock(10)")
            check("SELECT pg_try_advisory_lock(10)")
            check(locks)
            peer("SELECT pg_advisory_unlock_all()")
        check("BEGIN")
        check("SELECT pg_advisory_xact_lock(-1)")
        check("SAVEPOINT x")
        check("SELECT pg_advisory_xact_lock_shared(9), pg_advisory_lock(-2,1)")
        check(locks)
        check("ROLLBACK TO x")
        check(locks)
        check("ROLLBACK")
        check(locks)
        check("SELECT pg_advisory_unlock_all()")
        check(locks)
        check("SELECT pg_advisory_unlock(1234)")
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
        print(len(expected), 'advisory lock observations matched PostgreSQL')


if __name__ == '__main__':
    main()
