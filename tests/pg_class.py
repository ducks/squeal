"""Compare Discourse relation discovery and catalog visibility after DDL and restart."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


DISCOVERY = ("SELECT c.relname FROM pg_class c LEFT JOIN pg_namespace n ON n.oid = c.relnamespace "
             "WHERE n.nspname = ANY (current_schemas(false)) AND c.relname = 'site_settings' "
             "AND c.relkind IN ('r','p')")
INVENTORY = ("SELECT relname, relnamespace, relkind FROM pg_catalog.pg_class "
             "WHERE relnamespace = 2200 AND relname IN "
             "('site_settings','settings_pk','settings_by_name','settings_ids','settings_view') "
             "ORDER BY relname")


def schemas(port):
    results = []
    with closing(Client(port)) as client:
        for path in ['public', "''"]:
            assert error_code(query(client, f"SET search_path TO {path}")) is None
            for sql in [
                "SELECT current_schemas(false), current_schemas(true), current_schemas(NULL)",
                "SELECT current_schemas('yes')::text",
                "SELECT '{abc,def}'::name[]",
                "SELECT 'current_schemas'::regproc::oid",
            ]:
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
                results.append((sql, frames(events)))
            for fmt, value in [(0, b't'), (1, b'\x01')]:
                events = client.parse("SELECT current_schemas($1)")
                events += client.describe('S')
                events += client.bind([value], [fmt], [fmt])
                events += client.describe('P')
                events += client.execute()
                assert error_code(events) is None, events
                results.append((fmt, frames(events)))
                client.sync()
    return results


def observe(port, restarted=False):
    results = [] if restarted else schemas(port)
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            commands = [e['command'] for e in events if e['tag'] == 'C']
            fields = [(c['name'], c['oid'], c['length'], c['modifier'], c['format'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, commands, fields, rows(events)))

        if not restarted:
            check(DISCOVERY)
            check('CREATE TABLE site_settings (id integer, setting text)')
            check(DISCOVERY)
            check('ALTER TABLE site_settings ADD CONSTRAINT settings_pk PRIMARY KEY (id)')
            check('CREATE INDEX settings_by_name ON site_settings (setting)')
            check('CREATE SEQUENCE settings_ids')
            check('CREATE VIEW settings_view AS SELECT id FROM site_settings')
            check("SELECT oid, relname, relnamespace, relkind FROM pg_class "
                  "WHERE relnamespace = 11 AND relname IN "
                  "('pg_class','pg_type','pg_proc','pg_namespace','pg_range','pg_extension','pg_description') "
                  "ORDER BY relname")
            check("SELECT 'pg_catalog.pg_class'::regclass, 'pg_class'::regclass::oid")
            check("SET search_path = ''")
            check(DISCOVERY)
            check(INVENTORY)
            check('SET search_path = public')
            check('BEGIN')
            check('DROP INDEX settings_by_name')
            check('DROP VIEW settings_view')
            check('DROP TABLE site_settings')
            check(DISCOVERY)
            check(INVENTORY)
            check('ROLLBACK')
        check(DISCOVERY)
        check(INVENTORY)
        # Compare identities within each database. User OIDs need not coincide.
        for name in ['site_settings', 'settings_pk', 'settings_by_name', 'settings_ids', 'settings_view']:
            check(f"SELECT relname, relkind FROM pg_class WHERE oid = 'public.{name}'::regclass")
        if restarted:
            check('DROP VIEW settings_view')
            check('DROP TABLE site_settings')
            check('DROP SEQUENCE settings_ids')
            check(DISCOVERY)
            check(INVENTORY)
            check('CREATE VIEW site_settings AS SELECT 1 AS id')
            check(DISCOVERY)
            check(INVENTORY)
    return results


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-pg-class-') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restarted=True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                root = base / f'{layout}-{checkpoint}'
                actual = []
                for restarted in [False, True]:
                    server = Server(root, base, layout=layout, checkpoint=checkpoint)
                    try:
                        actual.extend(observe(server.port, restarted))
                    finally:
                        server.kill()
                for left, right in zip(expected, actual, strict=True):
                    assert left == right, (layout, checkpoint, left, right)
    return dict(comparisons=len(expected), restart_cases=4, upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
