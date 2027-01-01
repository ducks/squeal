"""Compare conditional deletion, dependency errors and role list atomicity."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            for target in ('table', 'view', 'sequence', 'index', 'schema', 'domain', 'type'):
                check(f'DROP {target} IF EXISTS absent')
            check('DROP TABLE IF EXISTS nowhere.absent')
            check('CREATE TABLE saved (k int)')
            check('CREATE INDEX by_key ON saved(k)')
            check('CREATE VIEW contents AS SELECT k FROM saved')
            check('DROP TABLE IF EXISTS saved', '2BP01')
            check('DROP TABLE IF EXISTS contents', '42809')
            check('DROP TRIGGER IF EXISTS vanished ON saved')
            check('DROP RULE IF EXISTS vanished ON saved')
            check('DROP VIEW IF EXISTS contents')
            check('DROP INDEX IF EXISTS by_key')
            check('BEGIN')
            check('DROP TABLE IF EXISTS saved')
            check('DROP TABLE IF EXISTS saved')
            check('ROLLBACK')
            check('INSERT INTO saved VALUES (4)')
            check('CREATE ROLE first_role')
            check('DROP ROLE first_role, missing_role', '42704')
            check('DROP ROLE IF EXISTS first_role, missing_role')
            check('DROP ROLE first_role', '42704')
            check('CREATE TYPE pair AS (x int, y text)')
            check('DROP TYPE IF EXISTS pair')
            check('CREATE DOMAIN token AS int')
            check('DROP DOMAIN IF EXISTS token')
            check('CREATE SEQUENCE ids')
            check('DROP SEQUENCE IF EXISTS ids')
            check('CREATE SCHEMA zone')
            check('DROP SCHEMA IF EXISTS zone')
            check('DROP FUNCTION IF EXISTS absent(int, text, int[])')
            check('DROP AGGREGATE IF EXISTS absent(int)')
            check('DROP CAST IF EXISTS (text AS text)')
            check('DROP FOREIGN DATA WRAPPER IF EXISTS absent')
            check('DROP FOREIGN TABLE IF EXISTS absent')
            check('DROP SERVER IF EXISTS absent')
            check('DROP DATABASE IF EXISTS absent WITH (FORCE)')
            check('DROP MATERIALIZED VIEW IF EXISTS nowhere.absent')
            check('SET client_min_messages = warning')
            check('DROP TABLE IF EXISTS silent')
        else:
            check('SELECT * FROM saved')
            check('DROP TABLE IF EXISTS saved')
            check('DROP TABLE IF EXISTS saved')
            check('DROP SEQUENCE IF EXISTS ids')
            check('DROP TYPE IF EXISTS pair')
    return records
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
            print(layout, len(actual), 'conditional drop observations matched PostgreSQL')
