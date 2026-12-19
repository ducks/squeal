"""PostgreSQL-only hstore contract. Requires the pinned contrib module installed."""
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
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def check(sql, expected=None, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                if expected is not None:
                    assert rows(events) == expected, (sql, events)
                report['cases'].append({'sql': sql, 'events': events})
            check('BEGIN')
            check('CREATE EXTENSION hstore WITH SCHEMA public')
            check("SELECT extversion FROM pg_extension WHERE extname = 'hstore'", [['1.8']])
            check('ROLLBACK')
            check("SELECT extname FROM pg_extension WHERE extname = 'hstore'", [])
            check('CREATE EXTENSION hstore WITH SCHEMA public')
            check('CREATE EXTENSION hstore', code='42710')
            check('CREATE EXTENSION IF NOT EXISTS hstore')
            check("SELECT ''::hstore::text", [['']])
            check("SELECT 'a=>1'::hstore::text", [['"a"=>"1"']])
            check("SELECT 'a=>NULL'::hstore::text", [['"a"=>NULL']])
            check("SELECT 'a=>\"NULL\"'::hstore::text", [['"a"=>"NULL"']])
            check("SELECT 'a=>1,b=>NULL'::hstore -> 'a'", [['1']])
            check("SELECT 'a=>1,b=>NULL'::hstore -> 'b'", [[None]])
            check("SELECT 'a=>1,b=>NULL'::hstore -> 'missing'", [[None]])
            check("SELECT 'a=>1,b=>NULL'::hstore ? 'b'", [['t']])
            check("SELECT defined('a=>1,b=>NULL'::hstore, 'b')", [['f']])
            check("SELECT 'a=>1,b=>2'::hstore @> 'a=>1'::hstore", [['t']])
            check("SELECT ('a=>1'::hstore || 'a=>2'::hstore) -> 'a'", [['2']])
            # Unknown RHS resolves to hstore, not the text-key overload.
            check("SELECT ('a=>1,b=>2'::hstore - 'a') ? 'a'", code='42601')
            check("SELECT ('a=>1,b=>2'::hstore - 'a'::text) ? 'a'", [['f']])
            check("SELECT 'missing_arrow'::hstore", code='42601')
            check("SELECT 'a=>1,'::hstore::text", [['"a"=>"1"']])
            check("SELECT 'a=>null'::hstore::text", [['"a"=>NULL']])
            check("SELECT 'long=>2,a=>1'::hstore::text", [['"a"=>"1", "long"=>"2"']])
            check("SELECT hstore('a', NULL)::text", [['"a"=>NULL']])
            check("SELECT encode(hstore_send('a=>1'::hstore), 'hex')", [['0000000100000001610000000131']])
            check("SELECT encode(hstore_send('a=>NULL'::hstore), 'hex')", [['000000010000000161ffffffff']])
            check('CREATE TABLE hstore_rows (id integer, data hstore)')
            check("INSERT INTO hstore_rows VALUES (1, 'a=>1'), (2, 'a=>NULL')")
            check("SELECT id, data -> 'a' FROM hstore_rows ORDER BY id", [['1', '1'], ['2', None]])
            check('DROP EXTENSION hstore', code='2BP01')
            check("SELECT set_config('search_path', '', false)", [['']])
            check("SELECT 'a=>1'::hstore", code='42704')
            check("SELECT 'a=>1'::public.hstore::text", [['"a"=>"1"']])
            check('SET search_path = public')
            check('BEGIN')
            check('DROP EXTENSION hstore CASCADE')
            check("SELECT extname FROM pg_extension WHERE extname = 'hstore'", [])
            check('ROLLBACK')
            check("SELECT data -> 'a' FROM hstore_rows WHERE id = 1", [['1']])
            check('DROP TABLE hstore_rows')
            check('DROP EXTENSION hstore')
            check("SELECT typname FROM pg_type WHERE typname = 'hstore'", [])
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
