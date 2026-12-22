"""Joined-view contracts: qualify inner joins, record outer-join gaps."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe():
    cases = [
        ('CREATE TABLE left_rows (id int)', None, []),
        ('CREATE TABLE right_rows (id int, label text)', None, []),
        ('INSERT INTO left_rows VALUES (1),(3)', None, []),
        ("INSERT INTO right_rows VALUES (1,NULL),(2,'second')", None, []),
        ("CREATE VIEW computed AS SELECT id,42 AS marker,coalesce(label,'fallback') AS label FROM right_rows", None, []),
        ("CREATE VIEW risky AS SELECT id,(CASE WHEN id=2 THEN 'bad' ELSE '10' END)::int AS value FROM right_rows", None, []),
        ('CREATE VIEW volatile_rows AS SELECT id,gen_random_uuid() AS token FROM right_rows', None, []),
        ('SELECT l.id,v.marker,v.label FROM left_rows l LEFT JOIN computed v ON l.id=v.id ORDER BY l.id',
         None, [['1', '42', 'fallback'], ['3', None, None]]),
        ('SELECT l.id,v.marker FROM left_rows l LEFT JOIN computed v ON false ORDER BY l.id',
         None, [['1', None], ['3', None]]),
        ('SELECT l.id FROM left_rows l JOIN risky v ON true ORDER BY l.id',
         None, [['1'], ['1'], ['3'], ['3']]),
        ('SELECT l.id,v.value FROM left_rows l LEFT JOIN risky v ON l.id=v.id ORDER BY l.id',
         '22P02', []),
        ('SELECT v.value FROM left_rows l JOIN risky v ON l.id=v.id', None, [['10']]),
        ('SELECT l.id,v.token IS NULL,v.token=v.token FROM left_rows l LEFT JOIN volatile_rows v ON l.id=v.id ORDER BY l.id',
         None, [['1', 'f', 't'], ['3', 't', None]]),
        ('INSERT INTO left_rows VALUES (2)', None, []),
        ('SELECT v.value FROM left_rows l JOIN risky v ON l.id=v.id WHERE l.id=1',
         None, [['10']]),
        ('SELECT v.value FROM left_rows l JOIN risky v ON l.id=v.id WHERE l.id=2',
         '22P02', []),
    ]
    report = {'scope': 'inner joins qualified; outer joins remain diagnostic',
              'upstream_pass_credit': 0, 'cases': [], 'inner_join_comparisons': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for sql, code, values in cases:
                outcomes = []
                for client in clients:
                    events = query(client, sql)
                    outcomes.append({'sqlstate': error_code(events), 'rows': rows(events)})
                assert outcomes[0] == {'sqlstate': code, 'rows': values}, (sql, outcomes[0])
                if 'LEFT JOIN' not in sql:
                    assert outcomes[1] == outcomes[0], (sql, outcomes)
                    if sql.startswith('SELECT'):
                        report['inner_join_comparisons'] += 1
                report['cases'].append({'sql': sql, 'postgres': outcomes[0], 'squeal': outcomes[1]})
            for client in clients:
                assert error_code(query(client, 'BEGIN')) is None
                sql = 'SELECT v.id FROM computed v JOIN left_rows l ON v.id=l.id ORDER BY v.id'
                assert error_code(client.named_parse(sql, 'snapshot')) is None
                assert error_code(client.named_bind('snapshot', portal='held')) is None
                assert error_code(query(client, "INSERT INTO right_rows VALUES (4,'later')")) is None
                assert error_code(query(client, 'INSERT INTO left_rows VALUES (4)')) is None
                events = client.named_execute(portal='held')
                assert error_code(events) is None and rows(events) == [['1'], ['2']], events
                assert error_code(query(client, 'ROLLBACK')) is None
            report['bind_snapshot_checks'] = 2
            for client in clients:
                sql = 'SELECT v.value FROM left_rows l JOIN risky v ON l.id=v.id WHERE l.id=$1'
                assert error_code(client.named_parse(sql, 'joined')) is None
                client.sync()
                for value, code, expected in [(b'1', None, [['10']]),
                                               (b'2', '22P02', []), (b'3', None, [])]:
                    assert error_code(client.named_bind('joined', values=[value])) is None
                    events = client.named_execute()
                    assert error_code(events) == code and rows(events) == expected, events
                    client.sync()
            report['prepared_inner_join_executions'] = 6
            for sql in [
                'CREATE VIEW filtered AS SELECT label,id FROM computed WHERE id=1',
                'CREATE VIEW nested AS SELECT id,label FROM filtered',
                'SELECT v.label,l.id,v.marker FROM computed v JOIN left_rows l ON v.id=l.id ORDER BY l.id',
                'SELECT a.id,b.id,a.label FROM nested a JOIN computed b ON a.id=b.id ORDER BY a.id',
                'SELECT a.id,b.id FROM computed a, nested b WHERE a.id=b.id ORDER BY a.id',
                'SELECT a.id,b.id,c.id FROM left_rows a JOIN (computed b JOIN nested c ON b.id=c.id) ON a.id=b.id ORDER BY a.id',
                'SELECT a.id,b.id,c.id FROM (nested a JOIN computed b ON a.id=b.id) JOIN left_rows c ON b.id=c.id ORDER BY a.id',
                'SELECT a.label,b.id FROM computed a JOIN left_rows b ON a.id=b.id WHERE a.id=ANY(ARRAY[1,3]) ORDER BY a.id',
                'SELECT a.id FROM computed a JOIN left_rows b ON a.id=b.id ORDER BY a.marker,a.id LIMIT 1 OFFSET 1',
                'SELECT DISTINCT a.marker FROM computed a JOIN left_rows b ON a.id=b.id',
                'SELECT a.id,b.id FROM computed a JOIN left_rows b ON false',
                'SELECT b.id FROM left_rows b JOIN computed a ON a.marker=42 AND a.id=b.id ORDER BY b.id',
                'SELECT a.id FROM computed a JOIN left_rows b ON a.id=ANY(ARRAY[b.id,9]) ORDER BY a.id',
                'SELECT a.id FROM computed a JOIN left_rows b ON CASE WHEN a.id IN (b.id,9) THEN true ELSE false END ORDER BY a.id',
                'SELECT a.id,b.id FROM computed a JOIN (left_rows b LEFT JOIN right_rows c ON b.id=c.id) ON a.id=b.id ORDER BY a.id',
            ]:
                outcomes = []
                for client in clients:
                    events = query(client, sql)
                    outcomes.append({'sqlstate': error_code(events), 'rows': rows(events)})
                assert outcomes[0]['sqlstate'] is None, (sql, outcomes)
                assert outcomes[1] == outcomes[0], (sql, outcomes)
                if sql.startswith('SELECT'):
                    report['inner_join_comparisons'] += 1
                report['cases'].append({'sql': sql, 'postgres': outcomes[0], 'squeal': outcomes[1]})
            for client in clients:
                assert error_code(client.named_parse('SELECT v.* FROM computed v JOIN left_rows l ON v.id=l.id', 'shape')) is None
                client.sync()
                changed = "CREATE OR REPLACE VIEW computed AS SELECT id,42 AS marker,coalesce(label,'fallback') AS label,7 AS extra FROM right_rows"
                assert error_code(query(client, changed)) is None
                assert error_code(client.named_bind('shape')) == '0A000'
                client.sync()
            report['prepared_shape_checks'] = 2
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(observe(), indent=2))
