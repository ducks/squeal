"""Compare reindex_storage with PostgreSQL."""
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

        check("CREATE TABLE stock(id int)")
        check("INSERT INTO stock VALUES(17),(18),(17)")
        check("CREATE INDEX stock_idx ON stock(id)")
        def node():
            events = query(client, "SELECT oid, relfilenode FROM pg_class WHERE relname='stock_idx'")
            assert error_code(events) is None, events
            [[oid, file]] = rows(events)
            assert int(file) > 0
            return oid, file
        def compare(previous):
            oid, file = node()
            results.append(("same oid, same storage", oid == previous[0], file == previous[1]))
            return oid, file
        first = node()
        check("BEGIN")
        check("REINDEX INDEX stock_idx")
        compare(first)
        check("ROLLBACK")
        compare(first)
        check("REINDEX TABLE stock")
        second = compare(first)
        check("REINDEX INDEX CONCURRENTLY stock_idx")
        third = compare(second)
        check("REINDEX INDEX stock_idx")
        compare(third)
        check("SELECT count(*) FROM stock WHERE id=17")
    return results


def stored(port):
    with closing(NamedClient(port)) as client:
        return rows(query(client, "SELECT oid,relfilenode FROM pg_class WHERE relname='stock_idx'"))


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
            snapshot = stored(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            assert stored(server.port) == snapshot
            with closing(NamedClient(server.port)) as client:
                assert error_code(query(client, "DROP INDEX stock_idx")) is None
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'reindex_storage observations matched PostgreSQL')


if __name__ == '__main__':
    main()
