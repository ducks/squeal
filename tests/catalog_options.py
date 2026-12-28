"""Compare superuser catalog option repairs with PostgreSQL."""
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
            check("CREATE TABLE logs (id int)")
            check("CREATE TABLE data_log (id int)")
            check("UPDATE pg_class SET reloptions='{fillfactor=61,old_flag=42}' WHERE oid='logs'::regclass")
        check("SELECT reloptions FROM pg_class WHERE oid='logs'::regclass")
        check("SELECT reloptions FROM pg_class WHERE oid='data_log'::regclass")
        if restart:
            check("ALTER TABLE logs RESET (old_flag)")
            check("SELECT reloptions FROM pg_class WHERE oid='logs'::regclass")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-catalog-options-') as temp:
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
        print(len(expected), 'catalog options observations matched PostgreSQL')


if __name__ == '__main__':
    main()
