"""Basic schema catalog lifecycle and durable recovery, including ordinary embedded schema elements."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'recovery': [], 'unsupported': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        clients = []
        try:
            sq = Server(base / 'squeal', base)
            clients = [NamedClient(port) for port in (pg.port, sq.port)]
            def check(sql, code=None):
                result = [query(c, sql) for c in clients]
                assert all(error_code(r) == code for r in result), (sql, result)
                assert normalized(result[0]) == normalized(result[1]), (sql, result)
                report['comparisons'].append(sql)
            for sql in ["SELECT set_config('search_path', '', false)", 'CREATE SCHEMA archive',
                        'SHOW search_path', "SELECT nspname::text FROM pg_namespace WHERE nspname = 'archive'",
                        'CREATE SCHEMA "Mixed.Dot"',
                        "SELECT nspname::text FROM pg_namespace WHERE nspname = 'Mixed.Dot'",
                        'BEGIN', 'CREATE SCHEMA rolled_back', 'ROLLBACK',
                        "SELECT nspname::text FROM pg_namespace WHERE nspname = 'rolled_back'",
                        'BEGIN', 'CREATE SCHEMA committed', 'COMMIT',
                        "SELECT nspname::text FROM pg_namespace WHERE nspname = 'committed'"]:
                check(sql)
            check('CREATE SCHEMA archive', '42P06')
            check('CREATE SCHEMA information_schema', '42P06')
            check('CREATE SCHEMA public', '42P06')
            check('CREATE SCHEMA pg_reserved', '42939')
            check("SELECT 'pg_namespace'::regclass::text")
            check('CREATE SCHEMA IF NOT EXISTS archive')
            check('CREATE TABLE archive.items (id integer)')
            check('DROP SCHEMA archive', '2BP01')
            check('DROP TABLE archive.items')
            check('DROP SCHEMA archive')
            check("SELECT set_config('search_path', ' ', false)")
            check('CREATE SCHEMA embedded CREATE UNIQUE INDEX items_idx ON items (id) '
                  'CREATE VIEW next_items AS SELECT id+1 AS id FROM items '
                  'CREATE TABLE items (id serial, title int UNIQUE)')
            check('SHOW search_path')
            check('INSERT INTO embedded.items DEFAULT VALUES')
            check('INSERT INTO embedded.items DEFAULT VALUES')
            check('SELECT id + 0 FROM embedded.next_items ORDER BY id')
            check('BEGIN')
            check('SET search_path TO public,embedded')
            check('CREATE SCHEMA broken CREATE VIEW v AS SELECT typo FROM items', '42703')
            check('ROLLBACK')
            check('SHOW search_path')
            check('SET search_path TO public,embedded')
            check('CREATE SCHEMA borrowed CREATE VIEW v AS SELECT id FROM items')
            check('SELECT id + 0 FROM borrowed.v ORDER BY id')
            check('DROP SCHEMA borrowed CASCADE')
            check('CREATE SCHEMA IF NOT EXISTS embedded CREATE TABLE x (k int)', '0A000')
            check('ALTER SCHEMA embedded RENAME TO moved')
            check('SELECT id + 0 FROM moved.items ORDER BY id')
            check('SELECT id + 0 FROM moved.next_items ORDER BY id')
            check('DROP SCHEMA moved CASCADE')
            check("SELECT nspname::text FROM pg_namespace WHERE nspname = 'embedded'")
        finally:
            for c in clients:
                c.close()
            if sq is not None:
                sq.kill()
            pg.kill()
        for checkpoint in (1, 10000):
            root = base / f'recovery-{checkpoint}'
            server = None
            client = None
            try:
                server = Server(root, base, checkpoint=checkpoint)
                client = NamedClient(server.port)
                for sql in ['CREATE SCHEMA durable', 'BEGIN', 'CREATE SCHEMA committed', 'COMMIT',
                            'BEGIN', 'CREATE SCHEMA rolled_back', 'ROLLBACK']:
                    assert error_code(query(client, sql)) is None, sql
                before = query(client, "SELECT oid, nspname::text FROM pg_namespace ORDER BY nspname")
                assert error_code(before) is None, before
                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(query(client, 'CREATE SCHEMA abandoned')) is None
                server.kill()
                client.close()
                client = None
                server = Server(root, base, checkpoint=checkpoint)
                client = NamedClient(server.port)
                after = query(client, "SELECT oid, nspname::text FROM pg_namespace ORDER BY nspname")
                assert error_code(after) is None and rows(before) == rows(after), (before, after)
                assert [r[1] for r in rows(after)] == ['committed', 'durable', 'information_schema', 'pg_catalog', 'public'], after
                assert error_code(query(client, 'CREATE SCHEMA later')) is None
                later = query(client, "SELECT oid FROM pg_namespace WHERE nspname = 'later'")
                assert int(rows(later)[0][0]) > max(int(r[0]) for r in rows(after)), later
                report['recovery'].append({'checkpoint_every': checkpoint, 'rows': rows(after), 'later': rows(later)})
            finally:
                if client is not None:
                    client.close()
                if server is not None:
                    server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
