"""PostgreSQL primary-key contract; no native compatibility credit."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import ROOT
from transaction_timeout_reference import reference

cases = [
    ('CREATE TABLE keys (a int, b int)', None),
    ('INSERT INTO keys VALUES (1,1),(1,2)', None),
    ('ALTER TABLE keys ADD CONSTRAINT keys_pkey PRIMARY KEY (a)', '23505'),
    ('ALTER TABLE keys ADD CONSTRAINT keys_pkey PRIMARY KEY (a,b)', None),
    ('INSERT INTO keys VALUES (1,1)', '23505'),
    ('INSERT INTO keys VALUES (NULL,3)', '23502'),
    ('ALTER TABLE keys ADD PRIMARY KEY (b)', '42P16'),
    ('SELECT * FROM keys ORDER BY a,b', None),
    ('BEGIN', None),
    ('ALTER TABLE keys DROP CONSTRAINT keys_pkey', None),
    ('INSERT INTO keys VALUES (1,1)', None),
    ('ROLLBACK', None),
    ('INSERT INTO keys VALUES (1,1)', '23505'),
    ('CREATE TABLE nullable (id int)', None),
    ('INSERT INTO nullable VALUES (NULL)', None),
    ('ALTER TABLE nullable ADD PRIMARY KEY (id)', '23502'),
    ('INSERT INTO nullable VALUES (NULL)', None),
    ('SELECT * FROM nullable', None),
    ('CREATE TABLE decimal_keys (value numeric)', None),
    ('ALTER TABLE decimal_keys ADD PRIMARY KEY (value)', None),
    ('INSERT INTO decimal_keys VALUES (1.0)', None),
    ('INSERT INTO decimal_keys VALUES (1.00)', '23505'),
    ('CREATE TABLE float_keys (value double precision)', None),
    ('ALTER TABLE float_keys ADD PRIMARY KEY (value)', None),
    ("INSERT INTO float_keys VALUES ('NaN'),('-0')", None),
    ("INSERT INTO float_keys VALUES ('NaN')", '23505'),
    ('INSERT INTO float_keys VALUES (0)', '23505'),
]
with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
    pg = reference(Path(temporary))
    client = NamedClient(pg.port)
    report = []
    try:
        for sql, code in cases:
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if sql == 'SELECT * FROM keys ORDER BY a,b':
                assert rows(events) == [['1', '1'], ['1', '2']], events
            if sql == 'SELECT * FROM nullable':
                assert rows(events) == [[None], [None]], events
            report.append({'sql': sql, 'rows': rows(events), 'events': events})
        print(json.dumps({'reference_only': True, 'upstream_pass_credit': 0, 'cases': report}, indent=2))
    finally:
        client.close()
        pg.kill()
