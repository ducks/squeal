"""Compare CREATE TABLE LIKE sources, clone independence and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            # User type OIDs depend on the catalog's allocation history.
            columns = [(c['name'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, code, columns, rows(events)))

        if not restart:
            fixture = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/stats_import.sql'
            for statement in fixture.read_text().split(';')[:4]:
                check(statement)
            check("CREATE TABLE public.test(unrelated int)")
            check("CREATE TABLE stats_import.test_clone (LIKE stats_import.test) "
                  "WITH (autovacuum_enabled = false)")
            check("INSERT INTO stats_import.test_clone(id,name) VALUES (9,'one'),(9,'two')")
            check("""INSERT INTO stats_import.test_clone(id,name,comp,arange,tags) VALUES
                     (10,'three',ROW(3,2.5::real,'x','2001-03-04'::date,'[1,2]'::jsonb)
                      ::stats_import.complex_type,'[2,7)','{blue,green}')""")
            check("INSERT INTO stats_import.test_clone(id) VALUES (NULL)", "23502")
            check("SELECT * FROM stats_import.test")
            check("CREATE TABLE public.copy_public (LIKE public.test)")
            check("CREATE SCHEMA target")
            check("CREATE TABLE stats_import.defaults (label text DEFAULT 'source')")
            check("CREATE TABLE target.copy (LIKE stats_import.defaults INCLUDING DEFAULTS)")
            check("INSERT INTO target.copy DEFAULT VALUES")
            check("DROP TABLE stats_import.defaults")
            check("CREATE TABLE target.absent (LIKE stats_import.missing)", "42P01")
            check("BEGIN")
            check("CREATE TABLE target.absent (LIKE stats_import.test)")
            check("ROLLBACK")
            check("SET search_path TO stats_import, public")
            check("CREATE TABLE target.absent (LIKE test)")
            check("INSERT INTO target.absent(id,name) VALUES (6,'six')")
            check("CREATE TEMP TABLE test (local_tag text)")
            check("CREATE TEMP TABLE local_copy (LIKE test)")
            check("SELECT * FROM local_copy")
            if native:
                # A shadowing temp source must not silently resolve to the permanent table.
                events = query(client, "CREATE TABLE target.mixed (LIKE test)")
                assert error_code(events) == "0A000", events
            check("CREATE TABLE target.mixed (LIKE public.test)")
            check("RESET search_path")
        check("SELECT * FROM public.copy_public")
        check("SELECT * FROM stats_import.test_clone ORDER BY name")
        check("SELECT reloptions FROM pg_class WHERE oid='stats_import.test_clone'::regclass")
        check("SELECT * FROM target.copy")
        check("SELECT * FROM target.absent")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart, True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'scoped LIKE observations matched PostgreSQL')
