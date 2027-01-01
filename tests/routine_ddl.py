"""Compare PL/pgSQL domain DDL, failure context and recovery with PostgreSQL."""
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
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            diagnostics = [e['fields'].get('W') for e in events if e['tag'] == 'E']
            results.append((sql, code, fields if not code else [], rows(events),
                            diagnostics, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            source = (ROOT / '.cache/postgresql-18.7/src/test/regress/sql/stats_import.sql').read_text()
            check("CREATE SCHEMA stats_import")
            for function in ('alter_during_import', 'drop_during_import_attr'):
                start = source.index(f'CREATE FUNCTION stats_import.{function}(')
                check(source[start:source.index('$$;', start) + 3])
            check("CREATE DOMAIN stats_import.reentrant_dom_attr2 AS text")
            check("CREATE FUNCTION stats_import.prune(int) RETURNS boolean STRICT LANGUAGE plpgsql "
                  "AS $$BEGIN\n -- drop on demand\n DROP DOMAIN stats_import.prunable;\n"
                  "RETURN false; END$$")
            check("CREATE DOMAIN stats_import.prunable AS int")
            check("CREATE FUNCTION stats_import.prune(text) RETURNS boolean "
                  "LANGUAGE SQL AS $$ SELECT true $$")
            check("SELECT stats_import.prune('keep'::text)")
            check("SELECT stats_import.prune(NULL::int)")
            check("SELECT stats_import.prune(1) AS changed")
            check("SELECT stats_import.prune(2)", '42704')
        check("SELECT proname,prosrc FROM pg_proc WHERE pronamespace = "
              "'stats_import'::regnamespace ORDER BY proname")
        call = "stats_import.drop_during_import_attr('00000000-0000-0000-0000-000000000000'::uuid)"
        if native:
            invalid = ("CREATE FUNCTION stats_import.invalid() RETURNS boolean LANGUAGE plpgsql "
                       "AS $$ BEGIN DROP DOMAIN stats_import.reentrant_dom_attr2; "
                       "RETURN true; END; DROP DOMAIN stats_import.reentrant_dom_attr2; $$")
            assert error_code(query(client, invalid)) == '42601'
            assert error_code(query(client, f'SELECT {call}, 3')) == '0A000'
        if not restart:
            check("BEGIN")
        check(f"SELECT {call}")
        check("SELECT typname FROM pg_type WHERE typname='reentrant_dom_attr2'")
        if restart:
            check(f"SELECT {call}", '42704')
        else:
            check("ROLLBACK")
            check("SELECT typname FROM pg_type WHERE typname='reentrant_dom_attr2'")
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
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'DDL function observations matched PostgreSQL')
