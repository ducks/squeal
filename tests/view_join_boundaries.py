"""Compare joined nonvolatile view boundaries with a real PostgreSQL server."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def check():
    setup = [
        'CREATE TABLE inputs (id int, label text)',
        "INSERT INTO inputs VALUES (1,'a'),(2,'a'),(3,'b')",
        'CREATE TABLE holders (id int)',
        'INSERT INTO holders VALUES (1),(3)',
        "CREATE VIEW risky AS SELECT id,label,(CASE WHEN id=2 THEN 'bad' ELSE '10' END)::int AS value FROM inputs",
        'CREATE VIEW limited AS SELECT * FROM risky LIMIT 2',
        'CREATE VIEW offset_view AS SELECT * FROM risky OFFSET 1 LIMIT 1',
        'CREATE VIEW ordered AS SELECT * FROM risky ORDER BY id',
        'CREATE VIEW ordered_page AS SELECT * FROM risky ORDER BY id LIMIT 1',
        'CREATE VIEW distinct_labels AS SELECT DISTINCT label FROM inputs',
        'CREATE VIEW distinct_risky AS SELECT DISTINCT * FROM risky',
        'CREATE VIEW nested AS SELECT * FROM limited',
        'CREATE VIEW singleton AS SELECT 42 AS marker',
        'CREATE VIEW empty_singleton AS SELECT 42 AS marker WHERE false',
        'CREATE TABLE key_rows (id int)',
        'INSERT INTO key_rows VALUES (1),(1),(2),(NULL)',
        'CREATE VIEW key_view AS SELECT id FROM key_rows LIMIT NULL',
        'CREATE TABLE typed_keys (n numeric, f float8, label text)',
        "INSERT INTO typed_keys VALUES (1.0,'NaN','a'),(1.00,'NaN','a'),(2,0,'b'),(3,-0.0,'B'),(NULL,NULL,NULL)",
        'CREATE VIEW typed_view AS SELECT * FROM typed_keys LIMIT NULL',
    ]
    statements = [
        ('SELECT h.id,v.id FROM holders h JOIN limited v ON h.id=v.id ORDER BY h.id', None),
        ('SELECT h.id,v.id FROM holders h LEFT JOIN limited v ON h.id=v.id ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h JOIN limited v ON h.id=v.id LIMIT 1', '22P02'),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN limited v ON h.id=v.id LIMIT 1', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN limited v ON h.id=v.id ORDER BY h.id', '22P02'),
        ('SELECT h.id,v.id FROM holders h JOIN limited v ON true WHERE v.id=3', None),
        ('SELECT h.id,v.id FROM holders h LEFT JOIN limited v ON true WHERE v.id=3', None),
        ('SELECT h.id,v.id FROM holders h JOIN offset_view v ON true ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h JOIN offset_view v ON true LIMIT 1', '22P02'),
        ('SELECT h.id,v.id FROM holders h JOIN ordered v ON h.id=v.id ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h JOIN ordered v ON true LIMIT 1', '22P02'),
        ('SELECT h.id,v.value FROM holders h JOIN ordered v ON true WHERE v.id=1 ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN ordered v ON true WHERE v.id=1 ORDER BY h.id', None),
        ('SELECT h.id,v.id FROM holders h JOIN ordered_page v ON true ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h JOIN ordered_page v ON true LIMIT 1', '22P02'),
        ('SELECT h.id FROM holders h JOIN distinct_labels v ON true ORDER BY h.id', None),
        ('SELECT h.id,v.label FROM holders h LEFT JOIN distinct_labels v ON false ORDER BY h.id', None),
        ('SELECT h.id FROM holders h JOIN distinct_risky v ON true', '22P02'),
        ('SELECT h.id,v.id FROM holders h JOIN distinct_risky v ON true WHERE v.id=1 ORDER BY h.id', None),
        ('SELECT h.id,v.id FROM holders h JOIN nested v ON h.id=v.id ORDER BY h.id', None),
        ('SELECT h.id,v.marker FROM holders h JOIN singleton v ON true ORDER BY h.id', None),
        ('SELECT h.id,v.marker FROM holders h LEFT JOIN singleton v ON h.id=1 ORDER BY h.id', None),
        ('SELECT h.id,v.marker FROM holders h JOIN empty_singleton v ON true', None),
        ('SELECT h.id,v.marker FROM holders h LEFT JOIN empty_singleton v ON true ORDER BY h.id', None),
        ('SELECT v.marker,h.id FROM singleton v LEFT JOIN holders h ON false', None),
        ('SELECT h.id,v.id FROM holders h, limited v ORDER BY h.id,v.id', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN ordered v ON false ORDER BY h.id', None),
        ('SELECT h.id,v.value FROM holders h LEFT JOIN ordered v ON true WHERE h.id=999', None),
        ('SELECT a.id,b.id FROM key_rows a JOIN key_view b ON a.id=b.id ORDER BY a.id,b.id', None),
        ('SELECT a.id,b.id FROM key_rows a JOIN key_view b ON b.id=a.id ORDER BY a.id,b.id', None),
        ('SELECT a.n::text,b.n::text FROM typed_keys a JOIN typed_view b ON a.n=b.n ORDER BY a.n::text,b.n::text', None),
        ('SELECT a.n,b.n FROM typed_keys a JOIN typed_view b ON a.f=b.f ORDER BY a.n::text,b.n::text', None),
        ('SELECT a.n,b.n FROM typed_keys a JOIN typed_view b ON a.label=b.label ORDER BY a.n::text,b.n::text', None),
    ]
    report = {'upstream_pass_credit': 0, 'row_comparisons': 0, 'error_sqlstates': 0,
              'partial_rows_before_error_gaps': [], 'prepared_executions': 0, 'restart_reads': 0}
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
            for sql, code in statements:
                outcomes = []
                for client in clients:
                    events = query(client, sql)
                    outcomes.append({'sqlstate': error_code(events), 'rows': rows(events)})
                assert all(outcome['sqlstate'] == code for outcome in outcomes), (sql, outcomes)
                if code is None:
                    assert outcomes[0]['rows'] == outcomes[1]['rows'], (sql, outcomes)
                    report['row_comparisons'] += 1
                else:
                    report['error_sqlstates'] += 1
                    if outcomes[0]['rows'] != outcomes[1]['rows']:
                        report['partial_rows_before_error_gaps'].append({'sql': sql, 'postgres': outcomes[0], 'squeal': outcomes[1]})
            for client in clients:
                for name, sql, bindings in [
                    ('page', 'SELECT h.id,v.value FROM holders h LEFT JOIN limited v ON h.id=v.id LIMIT $1',
                     [(b'0', []), (b'1', [['1', '10']])]),
                    ('ordered', 'SELECT h.id,v.value FROM holders h LEFT JOIN ordered v ON true WHERE v.id=$1 ORDER BY h.id',
                     [(b'1', [['1', '10'], ['3', '10']]), (b'999', [])]),
                    ('limited', 'SELECT h.id,v.id FROM holders h LEFT JOIN limited v ON true WHERE v.id=$1 ORDER BY h.id',
                     [(b'1', [['1', '1'], ['3', '1']]), (b'3', [])]),
                    ('constant', 'SELECT h.id,v.marker FROM holders h LEFT JOIN singleton v ON h.id=$1 ORDER BY h.id',
                     [(b'1', [['1', '42'], ['3', None]]), (b'3', [['1', None], ['3', '42']])]),
                ]:
                    assert error_code(client.named_parse(sql, name)) is None
                    client.sync()
                    for value, expected in bindings:
                        assert error_code(client.named_bind(name, values=[value])) is None
                        events = client.named_execute()
                        assert error_code(events) is None and rows(events) == expected, (sql, events)
                        client.sync()
                        report['prepared_executions'] += 1
            clients[1].close()
            sq.kill()
            sq = Server(base / 'squeal', base)
            clients[1] = NamedClient(sq.port)
            for sql, code in statements:
                if code is not None:
                    continue
                expected = query(clients[0], sql)
                actual = query(clients[1], sql)
                assert error_code(actual) is None and rows(actual) == rows(expected), (sql, actual)
                report['restart_reads'] += 1
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
