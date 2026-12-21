"""Observe projection, filter and pagination boundaries before view read integration."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe():
    statements = [
        'CREATE TABLE eval_input (id int)',
        'INSERT INTO eval_input VALUES (0),(1),(2)',
        "CREATE VIEW eval_plain AS SELECT id,(CASE WHEN id=0 THEN 'bad' ELSE '10' END)::int AS quotient FROM eval_input",
        "CREATE VIEW eval_limited AS SELECT id,(CASE WHEN id=0 THEN 'bad' ELSE '10' END)::int AS quotient FROM eval_input ORDER BY id LIMIT 2",
        'SELECT id FROM eval_plain ORDER BY id',
        'SELECT quotient FROM eval_plain WHERE id > 0 ORDER BY id',
        'SELECT quotient FROM eval_plain LIMIT 0',
        'SELECT quotient FROM eval_plain OFFSET 1 LIMIT 1',
        'SELECT id FROM eval_limited ORDER BY id',
        'SELECT quotient FROM eval_limited WHERE id > 0',
        'SELECT quotient FROM eval_plain WHERE id=0',
        "SELECT (CASE WHEN id=0 THEN 'bad' ELSE '10' END)::int FROM eval_input OFFSET 1 LIMIT 1",
        "SELECT (CASE WHEN id=0 THEN 'bad' ELSE '10' END)::int FROM eval_input ORDER BY id OFFSET 1 LIMIT 1",
        'CREATE SEQUENCE eval_seq',
        "CREATE VIEW eval_volatile AS SELECT id,nextval('eval_seq') AS n FROM eval_input",
        'SELECT id FROM eval_volatile LIMIT 1',
        "SELECT currval('eval_seq')",
        'SELECT n,n FROM eval_volatile LIMIT 1',
        "SELECT currval('eval_seq')",
        'SELECT n FROM eval_volatile ORDER BY id OFFSET 1 LIMIT 1',
        "SELECT currval('eval_seq')",
    ]
    statements += [
        "CREATE VIEW eval_sorted_volatile AS SELECT id,(CASE WHEN id=1 THEN gen_random_uuid()::text ELSE '10' END)::int AS value FROM eval_input ORDER BY id",
        'SELECT id FROM eval_sorted_volatile LIMIT 1',
        'SELECT value FROM eval_sorted_volatile LIMIT 1',
        'SELECT id FROM eval_sorted_volatile OFFSET 1 LIMIT 1',
        'SELECT id FROM eval_sorted_volatile WHERE id=2',
        'SELECT value,value FROM eval_sorted_volatile WHERE id=0',
    ]
    expected = [
        (None, []), (None, []), (None, []), (None, []),
        (None, [['0'], ['1'], ['2']]), (None, [['10'], ['10']]),
        (None, []), ('22P02', []), (None, [['0'], ['1']]),
        ('22P02', []), ('22P02', []), ('22P02', []), ('22P02', []),
        (None, []), (None, []), (None, [['0']]), (None, [['1']]),
        (None, [['2', '2']]), (None, [['2']]), (None, [['4']]), (None, [['5']]),
    ]
    expected += [(None, []), (None, [['0']]), (None, [['10']]),
                 ('22P02', []), (None, [['2']]), (None, [['10', '10']])]
    report = {'scope': 'diagnostic observations, not a compatibility pass', 'cases': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            for sql, (code, values) in zip(statements, expected, strict=True):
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
