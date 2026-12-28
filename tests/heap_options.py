"""Compare table storage option validation with PostgreSQL."""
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
            check("CREATE TABLE logs (id int,v text) WITH (fillfactor=70,toast.vacuum_truncate=false,autovacuum_enabled=off)")
            for option in ["fillfactor=3","fillfactor=10,fillfactor=12","autovacuum_analyze_scale_factor=-1.5","autovacuum_enabled='bad'","invalid","bad.foo=0"]:
                check(f"CREATE TABLE bad (v int) WITH ({option})","22023")
            check("ALTER TABLE logs SET (fillfactor=50,autovacuum_analyze_scale_factor=0.3)")
            check("ALTER TABLE logs SET (toast.autovacuum_vacuum_cost_delay=30)")
            check("ALTER TABLE logs RESET (autovacuum_enabled=true)","42601")
        attrs="SELECT reloptions FROM pg_class WHERE oid='logs'::regclass"
        toast="SELECT reloptions FROM pg_class WHERE oid=(SELECT reltoastrelid FROM pg_class WHERE oid='logs'::regclass)"
        check(attrs)
        check(toast)
        if restart:
            check("ALTER TABLE logs RESET (fillfactor,autovacuum_enabled,autovacuum_analyze_scale_factor)")
            check("ALTER TABLE logs RESET (toast.vacuum_truncate)")
            check(attrs)
            check(toast)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-heap-options-') as temp:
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
        print(len(expected), 'heap options observations matched PostgreSQL')


if __name__ == '__main__':
    main()
