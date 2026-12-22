"""Reference contracts for joined views; native outcomes remain diagnostic."""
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
    report = {'scope': 'reference observations, native join execution is not qualified',
              'upstream_pass_credit': 0, 'cases': []}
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
                report['cases'].append({'sql': sql, 'postgres': outcomes[0], 'squeal': outcomes[1]})
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(observe(), indent=2))
