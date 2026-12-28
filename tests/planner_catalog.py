"""Compare session planner settings and wait events with PostgreSQL."""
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

        check("SELECT * FROM pg_settings WHERE name LIKE 'enable%' ORDER BY name")
        check("SET enable_seqscan=off")
        check("BEGIN")
        check("SET LOCAL enable_partitionwise_join=on")
        check("SET enable_mergejoin=off")
        check("SELECT name,setting,reset_val FROM pg_settings WHERE name LIKE 'enable%' ORDER BY name")
        check("ROLLBACK")
        check("SHOW enable_partitionwise_join")
        check("SHOW enable_mergejoin")
        check("SHOW enable_seqscan")
        check("RESET enable_seqscan")
        check("SET enable_sort='invalid'", "22023")
        check("SELECT type, count(*) FROM pg_wait_events GROUP BY type ORDER BY type COLLATE \"C\"")
        for offset in range(0,300,60):
            check(f"SELECT * FROM pg_wait_events ORDER BY type,name LIMIT 60 OFFSET {offset}")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-planner-catalog-') as temp:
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
        print(len(expected), 'planner catalog observations matched PostgreSQL')


if __name__ == '__main__':
    main()
