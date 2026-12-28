"""Compare virtual transaction, WAL and status cache counters with PostgreSQL."""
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

        check("SELECT count(*)>0 FROM pg_locks")
        check("SELECT mode,granted,virtualxid=virtualtransaction FROM pg_locks "
              "WHERE locktype='virtualxid' AND pid=pg_backend_pid()")
        check("SELECT * FROM pg_stat_slru LIMIT 0")
        check("SELECT * FROM pg_stat_wal LIMIT 0")
        check("SELECT count(*) FROM pg_stat_wal")
        check("SELECT count(*) FROM pg_stat_slru WHERE name='transaction'")
        check("SELECT wal_records>=0,wal_bytes>=0 FROM pg_stat_wal")
        check("SELECT blks_hit>=0,blks_read>=0 FROM pg_stat_slru WHERE name='transaction'")
        if not restart:
            check("CREATE TABLE activity (id int)")
            check("INSERT INTO activity VALUES (1)")
            check("SELECT wal_records>0,wal_bytes>0 FROM pg_stat_wal")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-runtime-stats-') as temp:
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
        print(len(expected), 'runtime stats observations matched PostgreSQL')


if __name__ == '__main__':
    main()
