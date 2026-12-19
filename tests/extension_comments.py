"""Live extension-comment semantics and process-kill durability checks."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference

DESCRIPTION = ("SELECT coalesce(d.description, NULL) AS description FROM pg_description AS d "
               "JOIN pg_extension AS e ON d.objoid = e.oid WHERE e.extname = 'hstore' "
               "AND d.classoid = 'pg_extension'::regclass AND d.objsubid = 0")


def qualify():
    report = {'comparisons': [], 'recovery': [], 'bounds': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None
        clients = []
        try:
            sq = Server(base / 'squeal', base)
            clients = [NamedClient(port) for port in (pg.port, sq.port)]
            def check(sql, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                assert normalized(events[0]) == normalized(events[1]), (sql, events)
                report['comparisons'].append({'sql': sql, 'events': events})
            check("COMMENT ON EXTENSION hstore IS 'missing'", '42704')
            check('BEGIN')
            check('CREATE EXTENSION hstore')
            check(DESCRIPTION)
            check('ROLLBACK')
            check(DESCRIPTION)
            check('CREATE EXTENSION hstore')
            check(DESCRIPTION)
            check("SELECT 'pg_description'::regclass::text")
            check("SELECT d.classoid::regclass::text, d.objsubid::bigint FROM pg_description AS d "
                  "JOIN pg_extension AS e ON d.objoid=e.oid WHERE e.extname='hstore'")
            for value in ["'first'", "'owner''s note 猫'", "' '", "NULL", "''", "'restored'"]:
                check(f'COMMENT ON EXTENSION "hstore" IS {value}')
                check(DESCRIPTION)
            check('BEGIN')
            check("COMMENT ON EXTENSION hstore IS 'rollback'")
            check(DESCRIPTION)
            check('ROLLBACK')
            check(DESCRIPTION)
            check('BEGIN')
            check('COMMENT ON EXTENSION hstore IS NULL')
            check('COMMIT')
            check(DESCRIPTION)
            check('CREATE EXTENSION IF NOT EXISTS hstore')
            check(DESCRIPTION)
            check("SELECT set_config('search_path','',false)")
            check("COMMENT ON EXTENSION hstore IS 'empty path'")
            check(DESCRIPTION)
            check("COMMENT ON EXTENSION missing IS 'no'", '42704')
            check(DESCRIPTION)
            # Squeal's explicit size limit, independent of PostgreSQL's larger limit.
            maximum = 'x' * (64 * 1024)
            result = query(clients[1], f"COMMENT ON EXTENSION hstore IS '{maximum}'")
            assert error_code(result) is None, result
            result = query(clients[1], f"COMMENT ON EXTENSION hstore IS '{maximum}x'")
            assert error_code(result) == '54000', result
            assert rows(query(clients[1], DESCRIPTION)) == [[maximum]]
            report['bounds'].append({'max_bytes': len(maximum), 'rejected_bytes': len(maximum)+1, 'sqlstate': '54000'})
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
                def ok(sql):
                    events = query(client, sql)
                    assert error_code(events) is None, (sql, events)
                    return events
                ok('CREATE EXTENSION hstore')
                ok("COMMENT ON EXTENSION hstore IS 'durable 猫'")
                oid = rows(ok("SELECT oid::text FROM pg_extension WHERE extname='hstore'"))
                ok('BEGIN')
                ok("COMMENT ON EXTENSION hstore IS 'abandoned'")
                server.kill()
                client.close()
                client = None
                server = Server(root, base, checkpoint=checkpoint)
                client = NamedClient(server.port)
                assert rows(ok(DESCRIPTION)) == [['durable 猫']]
                assert rows(ok("SELECT oid::text FROM pg_extension WHERE extname='hstore'")) == oid
                ok('COMMENT ON EXTENSION hstore IS NULL')
                server.kill()
                client.close()
                client = None
                server = Server(root, base, checkpoint=checkpoint)
                client = NamedClient(server.port)
                assert rows(ok(DESCRIPTION)) == []
                report['recovery'].append({'checkpoint': checkpoint, 'extension_oid': oid, 'comment_recovered': True, 'deletion_recovered': True})
            finally:
                if client is not None:
                    client.close()
                if server is not None:
                    server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
