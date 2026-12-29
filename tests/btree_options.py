"""Compare B-tree fillfactor options with PostgreSQL."""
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
            check("INSERT INTO logs SELECT x FROM generate_series(1,200) x")
            check("CREATE INDEX lookup ON logs(id) WITH (fillfactor=50)")
            for option in ["fillfactor=3","fillfactor=12,fillfactor=15","invalid=5","bad.foo=0"]:
                check(f"CREATE INDEX lookup ON logs(id) WITH ({option})","22023")
        attrs="SELECT reloptions FROM pg_class WHERE oid='lookup'::regclass"
        check(attrs)
        if not restart:
            check("ALTER INDEX lookup SET (fillfactor=70)")
            check("REINDEX INDEX lookup")
        check(attrs)
        check("SELECT pg_get_indexdef('lookup'::regclass)")
        check("SELECT id FROM logs WHERE id=7")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-btree-options-') as temp:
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
        print(len(expected), 'btree options observations matched PostgreSQL')


if __name__ == '__main__':
    main()
