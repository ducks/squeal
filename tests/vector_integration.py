"""Live scalar vector installation, SQL, rollback and catalog observations."""
import json
import struct
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from halfvec_reference import reference, rows
from search_path_reference import NamedClient
from storage import ROOT, Server


def qualify():
    report = {'exact_sql_conversations': 0, 'sqlstate_checks': 0, 'identity_checks': 0,
              'catalog_relative_wire_conversations': 0,
              'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            assert error_code(query(clients[0], 'DROP EXTENSION vector')) is None

            def check(sql, code=None):
                events = [query(client, sql) for client in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    report['exact_sql_conversations'] += 1
                else:
                    report['sqlstate_checks'] += 1
                return events

            identity = "SELECT oid FROM pg_type WHERE typname IN ('vector','halfvec') ORDER BY typname"
            for ty in ['vector', 'halfvec']:
                check(f'SELECT NULL::{ty}', '42704')
                check(f'SELECT {ty}_in(NULL,0,-1)', '42883')
            check('BEGIN')
            check("CREATE TYPE halfvec AS ENUM ('existing')")
            check("SELECT 'existing'::halfvec::text")
            check('CREATE EXTENSION vector', '42710')
            check('ROLLBACK')
            check('BEGIN')
            check('CREATE EXTENSION vector')
            old = [rows(query(client, identity)) for client in clients]
            check("SELECT vector_in('[1,-0]',0,2)::text, halfvec_in('[1,-0]',0,2)::text")
            check('ROLLBACK')
            check("SELECT coalesce(typname,NULL)::text FROM pg_type WHERE typname IN ('vector','halfvec') ORDER BY typname")
            check('CREATE EXTENSION vector WITH SCHEMA public')
            current = [rows(query(client, identity)) for client in clients]
            for discarded, installed in zip(old, current):
                assert len(discarded) == len(installed) == 2
                assert set(map(tuple, discarded)).isdisjoint(map(tuple, installed))
                report['identity_checks'] += 1
            check('CREATE EXTENSION vector', '42710')
            check('CREATE EXTENSION IF NOT EXISTS vector')
            check("SELECT coalesce(extname,NULL)::text, coalesce(extversion,NULL) FROM pg_extension WHERE extname='vector'")
            check("SELECT coalesce(typname,NULL)::text, coalesce(typinput,NULL)::text FROM pg_type WHERE typname IN ('vector','halfvec') ORDER BY typname")
            for ty in ['vector', 'halfvec']:
                for value in ['[1,2]', '[0,-0]', '[1e-100,-1e-100]']:
                    check(f"SELECT '{value}'::{ty}::text, {ty}_in('{value}',0,2)::text")
                check(f'SELECT {ty}_in(NULL,NULL,NULL)::text')
                check(f"SELECT {ty}_in('[1]',0,2)", '22000')
                check(f"SELECT '[NaN]'::{ty}", '22000')
                check(f"SELECT '[1]'::{ty}(0)", '22023')
                check(f"SELECT '[1]'::{ty}='[1]'::{ty}, '[0]'::{ty}='[-0]'::{ty}")
            description = "SELECT coalesce(d.description,NULL) FROM pg_description AS d JOIN pg_extension AS e ON d.objoid=e.oid WHERE e.extname='vector' AND d.classoid='pg_extension'::regclass AND d.objsubid=0"
            check(description)
            check("COMMENT ON EXTENSION vector IS 'durable vectors'")
            check('BEGIN')
            check('COMMENT ON EXTENSION vector IS NULL')
            check(description)
            check('ROLLBACK')
            check(description)
            check('SET search_path=\'\'')
            for ty in ['vector', 'halfvec']:
                check(f"SELECT '[1]'::{ty}", '42704')
                check(f"SELECT public.{ty}_in('[1]',0,-1)::text")
                check(f"SELECT 'public.{ty}_in'::regproc::text")
                check(f"SELECT {ty}_in('[1]',0,-1)", '42883')
            check('SET search_path=public')
            for index, ty, binary in [(0, 'halfvec', struct.pack('!hhHH', 2, 0, 0, 0x8000)),
                                      (1, 'vector', struct.pack('!hhII', 2, 0, 0, 0x80000000))]:
                for parameter_format in [0, 1]:
                    for result_format in [0, 1]:
                        for null in [False, True]:
                            observations = []
                            for client, installed in zip(clients, current):
                                oid = int(installed[index][0])
                                payload = None if null else (binary if parameter_format else b'[0,-0]')
                                events = client.parse('SELECT $1 AS value', [oid])
                                events += client.bind([payload], [parameter_format], [result_format])
                                events += client.describe('P')
                                events += client.execute()
                                events += client.sync()
                                assert error_code(events) is None, (ty, events)
                                expected = None if null else (binary if result_format else b'[0,-0]').hex()
                                assert [e['value_hex'] for e in events if e['tag'] == 'D'] == [[expected]], events
                                for event in events:
                                    if event['tag'] == 'T':
                                        assert event['columns'][0]['oid'] == oid, event
                                        event['columns'][0]['oid'] = f'{ty}-catalog-oid'
                                observations.append([
                                    ('T', event['columns']) if event['tag'] == 'T' else normalized([event])[0]
                                    for event in events
                                ])
                            assert observations[0] == observations[1], (ty, observations)
                            report['catalog_relative_wire_conversations'] += 1
            check("CREATE TABLE vectors (id int, dense vector(2) DEFAULT '[0,-0]', half halfvec(2) DEFAULT '[0,-0]')")
            check('INSERT INTO vectors(id) VALUES(1)')
            check("INSERT INTO vectors VALUES(2,'[1,2]','[1,2]')")
            check("SELECT coalesce(id,NULL),dense::text,half::text FROM vectors ORDER BY id")
            check("INSERT INTO vectors VALUES(3,'[1]','[1,2]')", '22000')
            check("SELECT coalesce(id,NULL),dense::text,half::text FROM vectors ORDER BY id")
        finally:
            for client in clients:
                client.close()
            pg.kill()
            sq.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
