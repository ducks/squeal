"""Qualify lazy evaluation and per-execution reuse of joined volatile views."""
import json
import tempfile
import uuid
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def check():
    setup = [
        'CREATE TABLE inputs (id int)', 'INSERT INTO inputs VALUES (1),(2)',
        'CREATE TABLE holders (id int)', 'INSERT INTO holders VALUES (1),(3)',
        'CREATE VIEW tokens AS SELECT id,gen_random_uuid() AS token FROM inputs',
        'CREATE VIEW one_token AS SELECT gen_random_uuid() AS token',
        'CREATE VIEW limited AS SELECT * FROM tokens LIMIT 1',
        'CREATE VIEW offset_view AS SELECT * FROM tokens OFFSET 1 LIMIT 1',
        'CREATE VIEW nested AS SELECT id,token FROM tokens WHERE id>0',
        "CREATE VIEW risky AS SELECT id,(CASE WHEN id=2 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM inputs",
        'CREATE VIEW sorted_tokens AS SELECT * FROM tokens ORDER BY id',
        'CREATE VIEW distinct_tokens AS SELECT DISTINCT id,token FROM tokens ORDER BY id',
        'CREATE VIEW sorted_page AS SELECT * FROM sorted_tokens OFFSET 1 LIMIT 1',
        'CREATE VIEW sorted_risky AS SELECT * FROM risky ORDER BY id',
        "CREATE VIEW deferred_risky AS SELECT id,(CASE WHEN id=2 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM inputs ORDER BY id",
        'CREATE VIEW risky_sort_key AS SELECT * FROM risky ORDER BY value',
        'CREATE VIEW distinct_risky AS SELECT DISTINCT id,value FROM risky',
        'CREATE VIEW skipped_risky AS SELECT * FROM sorted_risky OFFSET 1',
    ]
    cases = [
        ('SELECT h.id,v.id,v.token=v.token FROM holders h JOIN tokens v ON true ORDER BY h.id,v.id', None),
        ('SELECT h.id,v.id,v.token=v.token FROM holders h LEFT JOIN tokens v ON h.id=v.id ORDER BY h.id', None),
        ('SELECT h.id,v.token IS NULL FROM holders h LEFT JOIN one_token v ON h.id=1 ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN risky v ON true LIMIT 1', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN risky v ON true LIMIT 0', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN risky v ON false ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN risky v ON true WHERE v.id=1 ORDER BY h.id', None),
        ('SELECT h.id FROM holders h JOIN risky v ON true', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN risky v ON true LIMIT 2', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN sorted_risky v ON true LIMIT 1', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN deferred_risky v ON true LIMIT 1', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN deferred_risky v ON true LIMIT 2', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN sorted_risky v ON true LIMIT 2', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN risky_sort_key v ON true LIMIT 1', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN distinct_risky v ON true LIMIT 1', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN skipped_risky v ON true LIMIT 1', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN sorted_risky v ON false ORDER BY h.id', None),
    ]
    report = {'upstream_pass_credit': 0, 'row_comparisons': 0, 'error_sqlstates': 0,
              'reuse_checks': 0, 'prepared_executions': 0, 'partial_rows_before_error_gaps': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for client in clients:
                for sql in setup:
                    events = query(client, sql)
                    assert error_code(events) is None, (sql, events)
            for sql, expected in cases:
                outcomes = []
                for client in clients:
                    events = query(client, sql)
                    outcomes.append({'sqlstate': error_code(events), 'rows': rows(events)})
                assert all(outcome['sqlstate'] == expected for outcome in outcomes), (sql, outcomes)
                if expected is None:
                    assert outcomes[0]['rows'] == outcomes[1]['rows'], (sql, outcomes)
                    report['row_comparisons'] += 1
                else:
                    report['error_sqlstates'] += 1
                    if outcomes[0]['rows'] != outcomes[1]['rows']:
                        report['partial_rows_before_error_gaps'].append({'sql': sql, 'postgres': outcomes[0], 'squeal': outcomes[1]})
            for client in clients:
                for name, expected_ids in [('tokens', ['1', '2']), ('limited', ['1']),
                                           ('offset_view', ['2']), ('nested', ['1', '2']),
                                           ('sorted_tokens', ['1', '2']),
                                           ('distinct_tokens', ['1', '2']), ('sorted_page', ['2'])]:
                    sql = f'SELECT h.id,v.id,v.token FROM holders h JOIN {name} v ON true ORDER BY h.id,v.id'
                    events = query(client, sql)
                    values = rows(events)
                    assert error_code(events) is None and len(values) == 2 * len(expected_ids), (sql, events)
                    for identity in expected_ids:
                        matches = [(holder, token) for holder, row_id, token in values if row_id == identity]
                        assert [holder for holder, _ in matches] == ['1', '3'], matches
                        assert len({token for _, token in matches}) == 1, matches
                        assert uuid.UUID(matches[0][1]).version == 4
                    report['reuse_checks'] += 1
                events = query(client, 'SELECT h.id,v.token FROM holders h JOIN one_token v ON true ORDER BY h.id')
                values = rows(events)
                assert error_code(events) is None and len(values) == 2, events
                assert values[0][1] == values[1][1] and uuid.UUID(values[0][1]).version == 4, values
                report['reuse_checks'] += 1
                events = query(client, 'SELECT DISTINCT v.id,v.token FROM holders h,tokens v ORDER BY v.id')
                values = rows(events)
                assert error_code(events) is None and [value[0] for value in values] == ['1', '2'], events
                assert all(uuid.UUID(value[1]).version == 4 for value in values), values
                report['reuse_checks'] += 1
                events = query(client, "SELECT v.id,pg_input_error_info.message FROM sorted_tokens v JOIN pg_input_error_info(gen_random_uuid()::text,'int') ON true ORDER BY v.id")
                values = rows(events)
                assert error_code(events) is None and len(values) == 2, events
                assert values[0][1] == values[1][1], values
                assert uuid.UUID(values[0][1].split('"')[1]).version == 4, values
                report['reuse_checks'] += 1
                sql = 'SELECT h.id,v.id,v.token FROM holders h JOIN tokens v ON true WHERE v.id=$1 ORDER BY h.id'
                assert error_code(client.named_parse(sql, 'tokens')) is None
                client.sync()
                previous = None
                for identity in [b'1', b'2', b'1']:
                    assert error_code(client.named_bind('tokens', values=[identity])) is None
                    events = client.named_execute()
                    values = rows(events)
                    assert error_code(events) is None and len(values) == 2, events
                    assert all(value[1] == identity.decode() for value in values), values
                    assert values[0][2] == values[1][2] and uuid.UUID(values[0][2]).version == 4, values
                    assert values[0][2] != previous
                    previous = values[0][2]
                    client.sync()
                    report['prepared_executions'] += 1
                sql = 'SELECT v.value FROM holders h LEFT JOIN risky v ON true LIMIT $1'
                assert error_code(client.named_parse(sql, 'page')) is None
                client.sync()
                for count, expected in [(b'1', None), (b'2', '22P02'), (b'1', None)]:
                    assert error_code(client.named_bind('page', values=[count])) is None
                    events = client.named_execute()
                    assert error_code(events) == expected, events
                    if expected is None:
                        assert rows(events) == [['10']], events
                    client.sync()
                    report['prepared_executions'] += 1
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
