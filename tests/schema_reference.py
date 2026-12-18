"""Pinned PostgreSQL schema contract. No Squeal compatibility credit."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference


def qualify():
    report = {'engine': 'PostgreSQL 18.7 reference only', 'squeal_pass_credit': 0, 'cases': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        pg = reference(Path(temporary))
        client = Client(pg.port)
        try:
            def check(sql, expected=None, code=None, notice=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                if expected is not None:
                    assert rows(events) == expected, (sql, events)
                if notice is not None:
                    assert any(e['tag'] == 'N' and e['fields']['C'] == notice for e in events), (sql, events)
                report['cases'].append({'sql': sql, 'events': events})

            check("SELECT set_config('search_path', '', false)", [['']])
            check('CREATE SCHEMA archive')
            check('SHOW search_path', [['']])
            check("SELECT nspname FROM pg_catalog.pg_namespace WHERE nspname = 'archive'", [['archive']])
            check('CREATE SCHEMA archive', code='42P06')
            check('CREATE SCHEMA IF NOT EXISTS archive', notice='42P06')
            check('CREATE SCHEMA pg_private', code='42939')
            check('CREATE SCHEMA IF NOT EXISTS pg_catalog', code='42939')
            check('CREATE SCHEMA "Mixed.Dot"')
            check('CREATE TABLE "Mixed.Dot".items (id integer)')
            check('INSERT INTO "Mixed.Dot".items VALUES (8)')
            check('SELECT id FROM "Mixed.Dot".items', [['8']])
            check('CREATE TABLE archive.items (id integer)')
            check('INSERT INTO archive.items VALUES (7)')
            check('SELECT id FROM items', code='42P01')
            check('SELECT id FROM archive.items', [['7']])
            check('CREATE TABLE missing.items (id integer)', code='3F000')
            check('SET search_path = archive, public')
            check('SELECT id FROM items', [['7']])
            check('CREATE TABLE born_here (id integer)')
            check('INSERT INTO born_here VALUES (9)')
            check('SELECT id FROM archive.born_here', [['9']])
            check('DROP SCHEMA archive', code='2BP01')
            check('SELECT id FROM archive.items', [['7']])
            check('BEGIN')
            check('CREATE SCHEMA transient')
            check("SELECT nspname FROM pg_namespace WHERE nspname = 'transient'", [['transient']])
            check('ROLLBACK')
            check("SELECT nspname FROM pg_namespace WHERE nspname = 'transient'", [])
            check('BEGIN')
            check('CREATE SCHEMA committed')
            check('COMMIT')
            check("SELECT nspname FROM pg_namespace WHERE nspname = 'committed'", [['committed']])
            check('BEGIN')
            check('DROP SCHEMA committed')
            check('ROLLBACK')
            check("SELECT nspname FROM pg_namespace WHERE nspname = 'committed'", [['committed']])
            check('DROP SCHEMA committed')
            check('DROP SCHEMA committed', code='3F000')
            check('DROP SCHEMA IF EXISTS committed', notice='00000')
            check('DROP SCHEMA archive CASCADE')
            check('SELECT id FROM archive.items', code='42P01')
            check('SHOW search_path', [['archive, public']])
            check('CREATE TABLE fallback (id integer)')
            check('INSERT INTO public.fallback VALUES (10)')
            check('SELECT id FROM public.fallback', [['10']])
            check('CREATE SCHEMA renamed_from')
            check('ALTER SCHEMA renamed_from RENAME TO renamed_to')
            check("SELECT nspname FROM pg_namespace WHERE nspname IN ('renamed_from', 'renamed_to')", [['renamed_to']])
            check('CREATE SCHEMA AUTHORIZATION nonexistent_role', code='42704')
        finally:
            client.close()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
