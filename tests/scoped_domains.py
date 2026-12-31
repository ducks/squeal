"""Compare schema-local domains with PostgreSQL, including restart."""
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
            source = (ROOT / '.cache/postgresql-18.7/src/test/regress/sql/stats_import.sql').read_text()
            check('CREATE SCHEMA stats_import')
            sections = [('CREATE DOMAIN stats_import.dom_int4', '-- warn: domain over a scalar'),
                        ('CREATE DOMAIN stats_import.dom_tsvector', '-- ok: mcelem and elem_count')]
            for start, end in sections:
                for stmt in source[source.index(start):source.index(end)].split(';'):
                    if stmt.strip():
                        check(stmt.strip())
            check('CREATE DOMAIN stats_import.dom_int4 AS integer', '42710')
            check('CREATE DOMAIN dom_int4 AS int')
            check('CREATE DOMAIN missing_schema.dom AS integer', '3F000')
            check('CREATE DOMAIN stats_import.scratch AS int4range')
            check('DROP DOMAIN stats_import.scratch')
            check('DROP DOMAIN stats_import.dom_range', '2BP01')
            check('CREATE ROLE reader618')
            check('SET ROLE reader618')
            check('SELECT NULL::stats_import.dom_int4', '42501')
            check("SELECT 'stats_import.dom_int4'::regtype", "42501")
            check('RESET ROLE')
        check("SELECT 'stats_import.dom_int4'::regtype, 'dom_int4'::regtype")
        check("SELECT typname, typbasetype::regtype FROM pg_type "
              "WHERE typnamespace = 'stats_import'::regnamespace AND typtype = 'd' ORDER BY typname")
        check("SELECT * FROM stats_import.test_dom ORDER BY id::int")
        check("SELECT * FROM stats_import.test_dom_ts ORDER BY id")
        check("SELECT '[2,4]'::stats_import.dom_range, '{[2,4]}'::stats_import.dom_mrange")
        check("SELECT 'the:2 quick:1'::stats_import.dom_tsvector")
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
            print(layout, len(actual), 'scoped domain observations matched PostgreSQL')
