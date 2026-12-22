"""Qualify actual plain-view reads; other view execution boundaries remain open."""
import json
import struct
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference
from view_evaluation_reference import observe
from wide_joins import qualify


def dependency_cases():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for client in clients:
                for sql in [
                    'CREATE TABLE items (id int)',
                    "CREATE VIEW oid_view AS SELECT 'items'::regclass::oid AS ref",
                    'CREATE VIEW self_view AS SELECT 1::oid AS ref',
                    "CREATE OR REPLACE VIEW self_view AS SELECT 'self_view'::regclass::oid AS ref",
                    "CREATE VIEW other_view AS SELECT 'self_view'::regclass::oid AS ref",
                ]:
                    events = query(client, sql)
                    assert error_code(events) is None, (sql, events)
                for sql in ["SELECT ref='items'::regclass::oid FROM oid_view",
                            "SELECT ref='self_view'::regclass::oid FROM self_view"]:
                    events = query(client, sql)
                    assert error_code(events) is None and rows(events) == [['t']], (sql, events)
                for sql in ['DROP TABLE items', 'DROP VIEW self_view']:
                    events = query(client, sql)
                    assert error_code(events) == '2BP01', (sql, events)
                for sql in ['DROP VIEW other_view', 'BEGIN', 'DROP VIEW self_view', 'ROLLBACK']:
                    events = query(client, sql)
                    assert error_code(events) is None, (sql, events)
                events = query(client, "SELECT ref='self_view'::regclass::oid FROM self_view")
                assert error_code(events) is None and rows(events) == [['t']], events
                for sql in ['DROP VIEW self_view', 'DROP VIEW oid_view', 'DROP TABLE items']:
                    events = query(client, sql)
                    assert error_code(events) is None, (sql, events)
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return {'engines': 2, 'cast_dependencies': True, 'self_reference_drop': True,
            'external_reference_blocks_drop': True, 'rollback': True}


def nested_cases():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for client in clients:
                for sql in ['CREATE TABLE items (id int)', 'INSERT INTO items VALUES (1),(2)',
                            'CREATE VIEW inner_view AS SELECT id FROM items WHERE id>0',
                            'CREATE VIEW outer_view AS SELECT * FROM inner_view WHERE id<2']:
                    events = query(client, sql)
                    assert error_code(events) is None, (sql, events)
                assert rows(query(client, 'SELECT * FROM outer_view')) == [['1']]
                assert error_code(query(client, 'DROP VIEW inner_view')) == '2BP01'
                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(client.named_parse('SELECT id FROM outer_view', 'nested')) is None
                assert error_code(client.named_bind('nested', portal='held')) is None
                events = query(client, 'CREATE OR REPLACE VIEW inner_view AS SELECT 7 AS id, 8 AS appended FROM items')
                assert error_code(events) is None, events
                assert rows(client.named_execute(portal='held')) == [['1']]
                assert error_code(query(client, 'COMMIT')) is None
                events = query(client, 'SELECT * FROM outer_view')
                assert error_code(events) is None and rows(events) == [], events
                assert error_code(query(client, 'CREATE OR REPLACE VIEW inner_view AS SELECT id,8 AS appended FROM items')) is None
                assert rows(query(client, 'SELECT * FROM outer_view')) == [['1']]
            clients[1].close()
            sq.kill()
            sq = Server(base / 'squeal', base)
            clients[1] = NamedClient(sq.port)
            events = query(clients[1], 'SELECT * FROM outer_view')
            assert error_code(events) is None and rows(events) == [['1']], events
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return {'engines': 2, 'transitive_snapshot': True, 'replacement': True,
            'frozen_wildcard': True, 'restart': True}


def boundary_cases():
    successful = 0
    errors = 0
    partial_row_gaps = []
    statements = [
        'CREATE TABLE items (id int)',
        'INSERT INTO items VALUES (1),(2),(3)',
        "CREATE VIEW limited AS SELECT id,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM items LIMIT 3",
        "CREATE VIEW ordered AS SELECT id,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM items ORDER BY id LIMIT 3",
        'CREATE VIEW nested AS SELECT id,value FROM limited',
        'CREATE VIEW skipped AS SELECT id,value FROM limited OFFSET 1 LIMIT 1',
        'SELECT value FROM limited LIMIT 1',
        'SELECT value FROM ordered LIMIT 1',
        'SELECT value FROM ordered WHERE id<3',
        'SELECT id FROM ordered',
        'SELECT id FROM nested',
        'SELECT value FROM nested LIMIT 1',
        'SELECT id FROM limited WHERE id<3',
        'SELECT value FROM limited WHERE id<3',
        'SELECT * FROM limited LIMIT 0',
        'SELECT * FROM skipped',
        'SELECT id FROM limited ORDER BY id DESC LIMIT 1',
        'SELECT id FROM limited WHERE id=ANY(ARRAY[1,2]) ORDER BY id',
        'SELECT value FROM limited OFFSET 2 LIMIT 1',
        'CREATE VIEW empty_view AS SELECT id,value FROM limited LIMIT 0',
        'SELECT * FROM empty_view',
        'CREATE VIEW null_limit AS SELECT id,value FROM limited LIMIT NULL',
        'SELECT value FROM null_limit LIMIT 1',
        'CREATE VIEW zero_offset AS SELECT id,value FROM limited OFFSET 0',
        'SELECT value FROM zero_offset LIMIT 1',
        'CREATE VIEW sorted_value AS SELECT value FROM limited ORDER BY value LIMIT 1',
        'SELECT 1 FROM sorted_value',
        "CREATE VIEW direct_null AS SELECT id,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM items LIMIT NULL",
        'SELECT value FROM direct_null WHERE id<3',
        "CREATE VIEW direct_offset AS SELECT id,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM items OFFSET 0",
        'SELECT value FROM direct_offset WHERE id<3',
        "CREATE VIEW ordered_free AS SELECT id,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM items ORDER BY id",
        "CREATE VIEW distinct_free AS SELECT DISTINCT id,(CASE WHEN id=3 THEN 'bad' ELSE '10' END)::int AS value FROM items",
        'SELECT value FROM ordered_free WHERE id<3 ORDER BY id',
        'SELECT value FROM distinct_free WHERE id<3 ORDER BY id',
        'SELECT id FROM ordered_free',
        'SELECT id FROM distinct_free ORDER BY id',
        'SELECT value FROM ordered_free LIMIT 1',
        'CREATE VIEW nested_ordered AS SELECT id,value FROM ordered_free ORDER BY id DESC',
        'SELECT value FROM nested_ordered WHERE id<3 ORDER BY id',
        'CREATE VIEW ordered_limited AS SELECT id,value FROM limited ORDER BY id',
        'SELECT value FROM ordered_limited WHERE id<3',
        'CREATE TABLE pairs (id int, label text)',
        "INSERT INTO pairs VALUES (1,'a'),(1,'b'),(1,'a'),(2,'c')",
        'CREATE VIEW distinct_pairs AS SELECT DISTINCT id,label FROM pairs',
        'SELECT id FROM distinct_pairs ORDER BY id',
        'SELECT label FROM distinct_pairs WHERE id=1 ORDER BY label',
        'SELECT label FROM distinct_pairs WHERE id=1 ORDER BY label DESC LIMIT 1',
        'CREATE VIEW volatile_view AS SELECT id,gen_random_uuid() AS token FROM items',
        'SELECT id,token=token FROM volatile_view ORDER BY id',
        "CREATE VIEW volatile_error AS SELECT id,(CASE WHEN id=3 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM items",
        'SELECT id FROM volatile_error LIMIT 1',
        'SELECT id FROM volatile_error WHERE id<3 ORDER BY id',
        'SELECT id FROM volatile_error',
        'SELECT id FROM volatile_error WHERE value IS NOT NULL',
        'SELECT id FROM volatile_error OFFSET 2 LIMIT 1',
        'SELECT value FROM volatile_error WHERE id=3',
        'SELECT id FROM volatile_error LIMIT 0',
        'CREATE VIEW nested_volatile AS SELECT id,token FROM volatile_view',
        'SELECT id,token=token FROM nested_volatile ORDER BY id',
        'CREATE VIEW limited_volatile AS SELECT id,token FROM volatile_view LIMIT 1',
        'SELECT token=token FROM limited_volatile',
        'CREATE VIEW sorted_uuid AS SELECT id,gen_random_uuid() AS token FROM items ORDER BY id',
        'SELECT id,token=token FROM sorted_uuid',
        "CREATE VIEW sorted_error AS SELECT id,(CASE WHEN id=2 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM items ORDER BY id",
        'SELECT id FROM sorted_error LIMIT 1',
        'SELECT value FROM sorted_error LIMIT 1',
        'SELECT id FROM sorted_error OFFSET 1 LIMIT 1',
        'SELECT id FROM sorted_error WHERE id=3',
        'SELECT id FROM sorted_error WHERE value=10',
        "CREATE VIEW sorted_error_key AS SELECT id,(CASE WHEN id=2 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM items ORDER BY value",
        'SELECT id FROM sorted_error_key LIMIT 1',
        'CREATE VIEW distinct_uuid AS SELECT DISTINCT id,gen_random_uuid() AS token FROM items',
        'SELECT id,token=token FROM distinct_uuid ORDER BY id',
        "CREATE VIEW distinct_error AS SELECT DISTINCT id,(CASE WHEN id=2 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM items",
        'SELECT id FROM distinct_error LIMIT 1',
        'SELECT value FROM distinct_error WHERE id=1',
        'SELECT id FROM sorted_error WHERE id<2 AND value IS NOT NULL',
        'CREATE VIEW mixed_nested AS SELECT id,value FROM sorted_error WHERE value IS NOT NULL ORDER BY id',
        'SELECT id FROM mixed_nested WHERE id<2',
        'SELECT id FROM sorted_error WHERE value IS NOT NULL AND id<2',
        'SELECT id FROM sorted_error WHERE id<2 OR value IS NOT NULL',
    ]
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for sql in statements:
                events = [query(client, sql) for client in clients]
                outcomes = [(error_code(event), rows(event)) for event in events]
                assert outcomes[0][0] == outcomes[1][0], (sql, outcomes)
                if outcomes[0][0] is None:
                    assert outcomes[0][1] == outcomes[1][1], (sql, outcomes)
                    successful += 1
                else:
                    errors += 1
                    if outcomes[0][1] != outcomes[1][1]:
                        partial_row_gaps.append({'sql': sql, 'postgres_rows': outcomes[0][1],
                                                 'squeal_rows': outcomes[1][1]})
                if sql.startswith(('CREATE', 'INSERT')):
                    assert outcomes[0][0] is None, (sql, outcomes)
            for client in clients:
                assert error_code(client.named_parse('SELECT value FROM limited LIMIT $1', 'page')) is None
                assert error_code(client.named_bind('page', values=[b'1'])) is None
                events = client.named_execute()
                assert error_code(events) is None and rows(events) == [['10']], events
                client.sync()
                for name in ['ordered_free', 'distinct_free', 'nested_ordered']:
                    sql = f'SELECT value FROM {name} WHERE id<$1 ORDER BY id LIMIT $2'
                    assert error_code(client.named_parse(sql, name)) is None
                    client.sync()
                    for values, expected in [([b'3', b'1'], [['10']]),
                                             ([b'1', b'5'], []),
                                             ([b'3', b'5'], [['10'], ['10']])]:
                        assert error_code(client.named_bind(name, values=values)) is None
                        events = client.named_execute()
                        assert error_code(events) is None and rows(events) == expected, (sql, values, events)
                        client.sync()
                assert error_code(client.named_parse('SELECT id,token=token FROM volatile_view WHERE id=$1', 'volatile')) is None
                assert error_code(client.named_bind('volatile', values=[b'2'])) is None
                events = client.named_execute()
                assert error_code(events) is None and rows(events) == [['2', 't']], events
                client.sync()
                assert error_code(client.named_parse('SELECT value FROM sorted_error WHERE id>$1 LIMIT $2', 'sorted_volatile')) is None
                client.sync()
                for first, code in [(b'0', None), (b'1', '22P02'), (b'2', None)]:
                    assert error_code(client.named_bind('sorted_volatile', values=[first, b'1'])) is None
                    events = client.named_execute()
                    assert error_code(events) == code, events
                    if code is None:
                        assert rows(events) == [['10']], events
                    client.sync()
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return {'successful_row_comparisons': successful, 'error_sqlstates': errors,
            'prepared_outer_limit': 2, 'prepared_pushed_filters': 18,
            'prepared_volatile_views': 2,
            'prepared_sorted_volatile_views': 6,
            'partial_rows_before_error_gaps': partial_row_gaps,
            'full_wire_match': not partial_row_gaps}


def portal_cases():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for client in clients:
                for sql in ['CREATE TABLE items (id int)', 'INSERT INTO items VALUES (1),(2)',
                            'CREATE VIEW read_view AS SELECT id FROM items']:
                    assert error_code(query(client, sql)) is None
                assert error_code(client.named_parse('SELECT * FROM read_view', 'shape')) is None
                client.sync()
                assert error_code(query(client, 'CREATE OR REPLACE VIEW read_view AS SELECT id,1 AS extra FROM items')) is None
                assert error_code(client.named_bind('shape')) == '0A000'
                client.sync()

                def execute(limit):
                    client.send('E', b'held\0' + struct.pack('!I', limit))
                    client.send('H')
                    return client.read_until({'C', 's', 'E'})

                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(client.named_parse('SELECT id FROM read_view ORDER BY id', 'scan')) is None
                assert error_code(client.named_bind('scan', portal='held')) is None
                assert error_code(query(client, 'INSERT INTO items VALUES (3)')) is None
                rest = execute(0)
                assert error_code(rest) is None and rows(rest) == [['1'], ['2']], rest
                assert error_code(query(client, 'COMMIT')) is None
                assert rows(query(client, 'SELECT id FROM read_view ORDER BY id')) == [['1'], ['2'], ['3']]

                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(client.named_bind('scan', portal='held')) is None
                dropped = query(client, 'DROP VIEW read_view')
                assert error_code(dropped) is None, dropped
                rest = execute(0)
                assert error_code(rest) is None and rows(rest) == [['1'], ['2'], ['3']], rest
                assert error_code(query(client, 'ROLLBACK')) is None
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return {'engines': 2, 'result_shape_change': True, 'bind_snapshot': True,
            'drop_view_keeps_bound_portal': True, 'portal_suspension_qualified': False}


def main():
    report = qualify(stored_view=True)
    observations = observe()
    selected = [4, 5, 6, 7, 8, 9, 10, 11, 12, 21, 22, 23, 24, 25, 26]
    for index in selected:
        case = observations['cases'][index]
        assert case['postgres'] == case['squeal'], case
    report['evaluation_rows_and_sqlstates_compared'] = len(selected)
    report['portals'] = portal_cases()
    report['dependencies'] = dependency_cases()
    report['nested'] = nested_cases()
    report['boundaries'] = boundary_cases()
    report['limitations'] = ['joined sorted/DISTINCT volatile views and direct volatile table functions', 'nextval in view expressions']
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
