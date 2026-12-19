"""Live hstore SQL/type installation and process recovery qualification."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code, copy
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': [], 'ordering': [], 'wire': [], 'recovery': [], 'upstream_pass_credit': 0}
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
                if code is None:
                    assert normalized(result[0]) == normalized(result[1]), (sql, result)
                report['comparisons'].append({'sql': sql, 'events': result})
            for sql in ['BEGIN', 'CREATE EXTENSION hstore WITH SCHEMA public',
                        "SELECT extname::text, coalesce(extversion,'') AS extversion FROM pg_extension WHERE extname='hstore'",
                        'ROLLBACK', "SELECT extname::text FROM pg_extension WHERE extname='hstore'",
                        'CREATE EXTENSION IF NOT EXISTS hstore WITH SCHEMA public',
                        'CREATE EXTENSION IF NOT EXISTS hstore',
                        "SELECT 'pg_extension'::regclass::text",
                        "SELECT typinput::text FROM pg_type WHERE typname='hstore'",
                        "SELECT 'hstore_in'::regproc::text",
                        "SELECT hstore_in('a=>1')::text", "SELECT hstore_out('a=>1'::hstore)",
                        "SELECT hstore_send('a=>1'::hstore)",
                        "SELECT 'a=>1'::hstore -> 'a'", "SELECT 'a=>NULL'::hstore ? 'a'",
                        "SELECT 'a=>1,b=>2'::hstore @> 'a=>1'::hstore",
                        "SELECT 'a=>1'::hstore <@ 'a=>1,b=>2'::hstore",
                        "SELECT ('a=>1'::hstore || 'a=>2'::hstore)::text",
                        "SELECT 'a=>1'::hstore -> 'a' = '1'",
                        "SELECT fetchval('a=>1,b=>NULL'::hstore,'a')",
                        "SELECT fetchval('a=>1,b=>NULL'::hstore,'b')",
                        "SELECT fetchval('a=>1,b=>NULL'::hstore,'missing')",
                        "SELECT exist('a=>NULL'::hstore,'a')", "SELECT defined('a=>NULL'::hstore,'a')",
                        "SELECT hs_contains('a=>1,b=>2'::hstore,'a=>1'::hstore)",
                        "SELECT hs_concat('a=>1'::hstore,'a=>2'::hstore)::text",
                        "SELECT delete('a=>1,b=>2'::hstore,'a'::text)::text",
                        "SELECT hstore('a',NULL)::text", "SELECT hstore(NULL,'a')::text",
                        "CREATE TABLE entries (id integer, data hstore DEFAULT 'a=>NULL')",
                        'INSERT INTO entries (id) VALUES (1)',
                        "INSERT INTO entries VALUES (2,'a=>1')",
                        'SELECT id::bigint, data::text FROM entries ORDER BY id',
                        "SELECT set_config('search_path','',false)",
                        "SELECT public.hstore_in('a=>1')::text",
                        "SELECT 'a=>1'::public.hstore::text"]:
                if sql == 'ROLLBACK':
                    for c in clients:
                        events = c.named_parse("SELECT 'a=>1'::hstore::text", 'abandoned_type')
                        assert error_code(events) is None, events
                        c.send('S')
                        c.read_until({'Z'})
                check(sql)
                if sql == 'ROLLBACK':
                    results = []
                    for c in clients:
                        events = c.named_bind('abandoned_type')
                        assert error_code(events) == '42704', events
                        c.send('S')
                        events += c.read_until({'Z'})
                        results.append(events)
                    report['wire'].append({'stale_after_rollback': results})
            check("SELECT 'a=>1'::hstore", '42704')
            check("SELECT hstore_in('a=>1')", '42883')
            check('SET search_path = public')
            check('CREATE EXTENSION hstore', '42710')
            check('CREATE TABLE hstore (id int)', '42710')
            check("SELECT 'bad'::hstore", '42601')
            check('SELECT 1::hstore', '42846')
            check("SELECT ''::hstore < ''::hstore", '42883')
            check("SELECT 'hstore'::regproc", '42725')
            check("SELECT 'delete'::regproc", '42725')
            check("CREATE TABLE copy_values (data hstore)")
            result = [copy(c, 'copy_values', b'a=>1\nb=>NULL\n', chunk=1) for c in clients]
            assert all(error_code(r) is None for r in result), result
            assert normalized(result[0]) == normalized(result[1]), result
            report['wire'].append({'copy': result})
            check('SELECT data::text FROM copy_values ORDER BY data')
            for fmt, data in [(0, b'a=>1'), (1, bytes.fromhex('0000000100000001610000000131'))]:
                results = []
                for c in clients:
                    oid = int(rows(query(c, "SELECT oid::text FROM pg_type WHERE typname='hstore'"))[0][0])
                    events = c.parse('SELECT $1::text', [oid])
                    assert error_code(events) is None, events
                    events += c.bind([data], formats=[fmt], results=[fmt])
                    assert error_code(events) is None, events
                    events += c.execute()
                    c.send('S')
                    events += c.read_until({'Z'})
                    assert error_code(events) is None, events
                    results.append(events)
                assert normalized(results[0]) == normalized(results[1]), results
                report['wire'].append({'format': fmt, 'events': results})
            values = ['', 'a=>NULL', 'a=>""', 'a=>b', 'ab=>""', '""=>ab',
                      'a=>1,b=>2', 'a=>2,b=>1', '猫=>值', 'a=>NULL,b=>""']
            for a in values:
                for b in values:
                    sql = f"SELECT hstore_cmp('{a}'::hstore, '{b}'::hstore), '{a}'::hstore = '{b}'::hstore"
                    result = [query(c, sql) for c in clients]
                    assert all(error_code(r) is None for r in result), (sql, result)
                    assert normalized(result[0]) == normalized(result[1]), (sql, result)
                    report['ordering'].append(sql)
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
                    result = query(client, sql)
                    assert error_code(result) is None, (sql, result)
                    return result
                ok('BEGIN')
                ok('CREATE EXTENSION hstore')
                rolled_oid = int(rows(ok("SELECT oid::text FROM pg_type WHERE typname='hstore'"))[0][0])
                ok('ROLLBACK')
                assert rows(ok("SELECT typname::text FROM pg_type WHERE typname='hstore'")) == []
                ok('CREATE EXTENSION hstore')
                oid = int(rows(ok("SELECT oid::text FROM pg_type WHERE typname='hstore'"))[0][0])
                assert oid > rolled_oid
                ok("CREATE TABLE durable (id int, data hstore DEFAULT 'a=>NULL')")
                ok('INSERT INTO durable (id) VALUES (1)')
                ok("INSERT INTO durable VALUES (2,'a=>1')")
                ok("CREATE TYPE standalone_enum AS ENUM ('saved')")
                before = rows(ok('SELECT id::bigint, data::text FROM durable ORDER BY id'))
                ok('BEGIN')
                ok("INSERT INTO durable VALUES (3,'a=>uncommitted')")
                client.close()
                client = None
                server.kill()
                server = Server(root, base, checkpoint=checkpoint)
                client = NamedClient(server.port)
                assert rows(ok('SELECT id::bigint, data::text FROM durable ORDER BY id')) == before
                assert rows(ok("SELECT oid::text FROM pg_type WHERE typname='hstore'")) == [[str(oid)]]
                assert rows(ok("SELECT fetchval(data,'a') FROM durable WHERE id=2")) == [['1']]
                assert rows(ok("SELECT 'saved'::standalone_enum::text")) == [['saved']]
                report['recovery'].append({'checkpoint': checkpoint, 'oid': oid, 'rolled_oid': rolled_oid, 'rows': before})
            finally:
                if client is not None:
                    client.close()
                if server is not None:
                    server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
