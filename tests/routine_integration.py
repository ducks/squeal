"""Live native trigger-function declarations, catalogs and transaction semantics."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from transaction_timeout_reference import reference
from storage import ROOT, Server


def qualify():
    report = {'exact_conversations': 0, 'sqlstate_checks': 0, 'identity_checks': 0, 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def check(sql, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    report['exact_conversations'] += 1
                else:
                    report['sqlstate_checks'] += 1
                return events

            def ids():
                events = [query(c, "SELECT oid FROM pg_proc WHERE proname='candidate'") for c in clients]
                assert all(error_code(e) is None and len(rows(e)) == 1 for e in events), events
                return [rows(e)[0][0] for e in events]

            create = 'CREATE FUNCTION routines.candidate() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$'
            check(create, '3F000')
            check('CREATE SCHEMA routines')
            check('BEGIN')
            check(create)
            first = ids()
            check('ROLLBACK')
            check(create)
            second = ids()
            assert all(a != b for a, b in zip(first, second))
            report['identity_checks'] += 2
            check(create, '42723')
            check("SELECT coalesce(p.proname,NULL),coalesce(n.nspname,NULL),coalesce(p.prosrc,NULL),coalesce(p.prorettype,NULL),coalesce(p.pronargs,NULL),coalesce(p.provolatile,NULL),coalesce(p.proisstrict,NULL),coalesce(p.prosecdef,NULL),coalesce(p.proparallel,NULL),coalesce(p.prokind,NULL),coalesce(p.proretset,NULL) FROM pg_proc AS p JOIN pg_namespace AS n ON p.pronamespace=n.oid WHERE p.proname='candidate'")
            check("SELECT 'routines.candidate'::regproc::text")
            check('SELECT routines.candidate()', '0A000')
            check('SELECT "routines.candidate"()', '42883')
            check('BEGIN')
            check('CREATE OR REPLACE FUNCTION routines.candidate() RETURNS trigger AS $$BEGIN RETURN NULL; END$$ LANGUAGE plpgsql')
            assert ids() == second
            report['identity_checks'] += 2
            check("SELECT coalesce(prosrc,NULL) FROM pg_proc WHERE proname='candidate'")
            check('ROLLBACK')
            check("SELECT coalesce(prosrc,NULL) FROM pg_proc WHERE proname='candidate'")
            check('BEGIN')
            check('DROP FUNCTION routines.candidate()')
            check("SELECT coalesce(proname,NULL) FROM pg_proc WHERE proname='candidate'")
            check('ROLLBACK')
            assert ids() == second
            report['identity_checks'] += 2
            bad = 'CREATE FUNCTION bad_body() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW;$$'
            check(bad, '42601')
            check('SET check_function_bodies=off')
            check(bad)
            check("SELECT coalesce(prosrc,NULL) FROM pg_proc WHERE proname='bad_body'")
            check('SELECT bad_body()', '0A000')
            check('SET check_function_bodies=on')
            check('CREATE OR REPLACE FUNCTION bad_body() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NULL; END$$')
            check('DROP FUNCTION bad_body()')
            check('DROP FUNCTION bad_body()', '42883')
            check('CREATE FUNCTION guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN IF NEW.absent=1 THEN RETURN NULL; END IF; RETURN NEW; END$$')
            check('SELECT guard()', '0A000')
            check("SELECT 'guard'::regproc::text")
            check("SET search_path=''")
            check('CREATE FUNCTION missing_path() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$', '3F000')
            check("SELECT 'public.guard'::regproc::text")
            check('DROP FUNCTION guard()', '42883')
            check('DROP FUNCTION public.guard()')
            check('DROP FUNCTION routines.candidate()')
            check('SET search_path=public')
            for schema, name in [('routines', 'Mixed.Name'), ('public', 'Has Space'), ('routines', 'unaccent')]:
                qualified = schema + '."' + name + '"'
                check(f'CREATE FUNCTION {qualified}() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$')
                check(f"SELECT '{qualified}'::regproc::text")
                check(f'SELECT {qualified}()', '0A000')
                check(f'DROP FUNCTION {qualified}()')
                check(f'SELECT {qualified}()', '42883')
            # Parse/Describe must not install a utility; Execute observes current settings.
            for c in clients:
                assert error_code(c.named_parse(bad, 'deferred')) is None
                assert error_code(c.named_describe('deferred')) is None
                c.send('S')
                c.read_until({'Z'})
            check("SELECT coalesce(proname,NULL) FROM pg_proc WHERE proname='bad_body'")
            check('SET check_function_bodies=off')
            for c in clients:
                assert error_code(c.named_bind('deferred')) is None
                events = c.named_execute()
                assert error_code(events) is None, events
                c.send('S')
                c.read_until({'Z'})
            check("SELECT coalesce(prosrc,NULL) FROM pg_proc WHERE proname='bad_body'")
            check('DROP FUNCTION bad_body()')
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    qualify()
