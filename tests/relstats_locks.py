"""Compare the transaction lifetime of table and index statistics locks."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            records.append((sql, rows(events)))

        for name, partition in [('measure', ''), ('parent', ' PARTITION BY RANGE(n)')]:
            index = name + '_idx'

            def locks():
                for relation in (name, index):
                    check("SELECT mode FROM pg_locks "
                          f"WHERE relation = '{relation}'::regclass "
                          "AND pid = pg_backend_pid() AND granted ORDER BY mode")

            check(f"CREATE TABLE {name}(n int){partition}")
            check(f"CREATE INDEX {index} ON {name}(n)")
            restore = ("SELECT pg_catalog.pg_restore_relation_stats("
                       f"'schemaname','public','relname','{index}','relpages',7::integer)")
            check("BEGIN")
            check(f"SELECT pg_clear_relation_stats('public','{name}')")
            locks()
            check("SAVEPOINT before_index")
            check(restore)
            check(restore)
            locks()
            check("ROLLBACK TO before_index")
            locks()
            check("COMMIT")
            locks()
            check("BEGIN")
            check(restore)
            locks()
            check("ROLLBACK")
            locks()
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-relstats-locks-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for pair in zip(expected, actual, strict=True):
            assert pair[0] == pair[1], pair
        print(len(actual), 'statistics lock comparisons matched PostgreSQL')
