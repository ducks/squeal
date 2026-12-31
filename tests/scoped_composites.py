"""Compare schema-qualified row types and their array identities through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            results.append((sql, code, rows(events),
                            [e["command"] for e in events if e["tag"] == "C"]))

        if not restart:
            path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/stats_import.sql'
            setup = path.read_text().split(';')[:4]
            assert len(setup) == 4
            for stmt in setup:
                check(stmt)
            check("""INSERT INTO stats_import.test(id,comp) VALUES (
                     1, ROW(2,1.5::real,'x','2001-03-04'::date,'[1,2]'::jsonb)
                        ::stats_import.complex_type)""")
            check("INSERT INTO stats_import.test(id,comp) VALUES (2,NULL)")
            check("CREATE TYPE complex_type AS (a text)")
            check("CREATE SCHEMA payroll")
            check("CREATE TYPE payroll.complex_type AS (id integer, detail jsonb)")
            check("CREATE TYPE payroll.complex_type AS (different text)", "42710")
            check("CREATE TYPE missing_scope.t AS (n int)", "3F000")
            check("CREATE ROLE reader589")
            check("SET ROLE reader589")
            check("CREATE TYPE payroll.hidden AS (id int)", "42501")
            check("SELECT NULL::payroll.complex_type", "42501")
            check("SELECT 'payroll.complex_type'::regtype", "42501")
            check("RESET ROLE")
            check("GRANT USAGE, CREATE ON SCHEMA payroll TO reader589")
            check("SET ROLE reader589")
            check("SELECT 'payroll.complex_type'::regtype")
            check("CREATE TYPE payroll.private_info AS (id integer)")
            check("DROP TYPE payroll.complex_type", "42501")
            check("DROP TYPE payroll.private_info")
            check("RESET ROLE")
            check("BEGIN")
            check("CREATE TYPE payroll.scratch AS (id int)")
            check("ROLLBACK")
            check("CREATE TYPE payroll.scratch AS (code text)")
            check("DROP TYPE payroll.scratch")
            check("ALTER SCHEMA payroll RENAME TO wages")
        check("SELECT 'stats_import.complex_type'::regtype, 'complex_type'::regtype")
        check("SELECT 'wages.complex_type[]'::regtype")
        check("SELECT typname FROM pg_type WHERE typnamespace='wages'::regnamespace ORDER BY typname")
        check("SELECT relname FROM pg_class WHERE relnamespace='wages'::regnamespace")
        check("SELECT ROW(5, '{\"b\":1,\"a\":false}'::jsonb)::wages.complex_type")
        check("SELECT (ROW(5, '{\"x\":2}'::jsonb)::wages.complex_type).detail")
        check("SELECT ARRAY[ROW(8, NULL)::wages.complex_type]")
        check("SELECT ROW('other')::complex_type")
        check("SELECT comp FROM stats_import.test ORDER BY id")
        check("SET DateStyle TO 'German, DMY'")
        check("SELECT comp FROM stats_import.test ORDER BY id")
        check("RESET DateStyle")
        check("DROP TYPE stats_import.complex_type", "2BP01")
        if restart:
            check("DROP TYPE wages.complex_type")
            check("DROP TYPE complex_type")
            check("DROP SCHEMA wages")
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
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'qualified composite observations matched PostgreSQL')
