"""Compare materialized views with PostgreSQL."""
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
        check("CREATE MATERIALIZED VIEW inventory AS SELECT id FROM stock")
        check("INSERT INTO stock VALUES (1),(2)")
        check("SELECT * FROM inventory")
        check("SELECT relkind FROM pg_class WHERE relname='inventory'")
        check("REFRESH MATERIALIZED VIEW inventory")
        check("SELECT * FROM inventory ORDER BY id")
        check("INSERT INTO inventory VALUES (3)", '42809')
        check("DROP TABLE stock", '2BP01')
        check("BEGIN")
        check("DELETE FROM stock")
        check("REFRESH MATERIALIZED VIEW inventory")
        check("SELECT * FROM inventory")
        check("ROLLBACK")
        check("SELECT * FROM inventory ORDER BY id")
        check("DROP MATERIALIZED VIEW inventory")
        check("DROP TABLE stock")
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
        print(len(expected), 'materialized views observations matched PostgreSQL')


if __name__ == '__main__':
    main()
