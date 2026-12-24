"""Compare the implemented named-key DDL and write path with PostgreSQL."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def check():
    cases = [
        ('CREATE TABLE keyed (a int,b int)', None),
        ('INSERT INTO keyed VALUES (1,1),(1,2)', None),
        ('ALTER TABLE keyed ADD CONSTRAINT keyed_pkey PRIMARY KEY (a)', '23505'),
        ('ALTER TABLE keyed ADD CONSTRAINT keyed_pkey PRIMARY KEY (a,b)', None),
        ('CREATE TABLE keyed_pkey (id int)', '42P07'),
        ('CREATE SEQUENCE keyed_pkey', '42P07'),
        ('CREATE VIEW keyed_pkey AS SELECT a FROM keyed', '42P07'),
        ('CREATE OR REPLACE VIEW keyed_pkey AS SELECT a FROM keyed', '42809'),
        ('INSERT INTO keyed VALUES (2,1),(1,1)', '23505'),
        ('SELECT * FROM keyed ORDER BY a,b', None),
        ('INSERT INTO keyed VALUES (NULL,3)', '23502'),
        ('ALTER TABLE keyed ADD CONSTRAINT second_key PRIMARY KEY (b)', '42P16'),
        ('BEGIN', None),
        ('ALTER TABLE keyed DROP CONSTRAINT keyed_pkey', None),
        ('INSERT INTO keyed VALUES (1,1)', None),
        ('ROLLBACK', None),
        ('INSERT INTO keyed VALUES (1,1)', '23505'),
        ('ALTER TABLE keyed DROP CONSTRAINT keyed_pkey', None),
        ('INSERT INTO keyed VALUES (NULL,3)', '23502'),
        ('CREATE TABLE keyed_pkey (id int)', None),
        ('CREATE TABLE fresh (id int)', None),
        ('BEGIN', None),
        ('ALTER TABLE fresh ADD CONSTRAINT fresh_pkey PRIMARY KEY (id)', None),
        ('ROLLBACK', None),
        ('INSERT INTO fresh VALUES (NULL),(NULL)', None),
        ('ALTER TABLE fresh ADD CONSTRAINT fresh_pkey PRIMARY KEY (id)', '23502'),
        ('INSERT INTO fresh VALUES (NULL)', None),
        ('SELECT * FROM fresh', None),
        ('CREATE TABLE decimals (n numeric)', None),
        ('ALTER TABLE decimals ADD CONSTRAINT decimals_pkey PRIMARY KEY (n)', None),
        ('INSERT INTO decimals VALUES (1.0)', None),
        ('INSERT INTO decimals VALUES (1.00)', '23505'),
        ('DROP TABLE decimals', None),
        ('CREATE TABLE decimals_pkey (id int)', None),
        ('CREATE TABLE generated (id int)', None),
        ('CREATE TABLE generated_pkey (id int)', None),
        ('ALTER TABLE generated ADD PRIMARY KEY (id)', None),
        ("SELECT 'generated_pkey1'::regclass::text", None),
        ('INSERT INTO generated VALUES (1)', None),
        ('CREATE TABLE named_collision (id int, CONSTRAINT same_name CHECK (id > 0))', None),
        ('ALTER TABLE named_collision ADD CONSTRAINT same_name PRIMARY KEY (id)', '42710'),
        ('INSERT INTO named_collision VALUES (NULL)', None),
        ('CREATE TABLE named_required (id int CONSTRAINT required_name NOT NULL)', None),
        ('ALTER TABLE named_required ADD CONSTRAINT required_name PRIMARY KEY (id)', '42710'),
        ('CREATE TABLE bad_columns (id int)', None),
        ('ALTER TABLE bad_columns ADD PRIMARY KEY (id,id)', '42701'),
        ('ALTER TABLE bad_columns ADD PRIMARY KEY (missing)', '42703'),
        ('CREATE TABLE index_dependency (id int)', None),
        ('ALTER TABLE index_dependency ADD PRIMARY KEY (id)', None),
        ("CREATE VIEW index_reference AS SELECT 'index_dependency_pkey'::regclass AS idx", None),
        ('ALTER TABLE index_dependency DROP CONSTRAINT index_dependency_pkey', '2BP01'),
        ('DROP TABLE index_dependency', '2BP01'),
        ('DROP VIEW index_reference', None),
        ('DROP TABLE index_dependency', None),
        ('INSERT INTO generated VALUES (1)', '23505'),
        ('ALTER TABLE generated DROP CONSTRAINT generated_pkey1', None),
        ('INSERT INTO generated VALUES (1)', None),
    ]
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        report = []
        try:
            for sql, code in cases:
                results = []
                for client in clients:
                    events = query(client, sql)
                    results.append({'sqlstate': error_code(events), 'rows': rows(events)})
                assert all(result['sqlstate'] == code for result in results), (sql, results)
                assert results[0] == results[1], (sql, results)
                report.append({'sql': sql, 'result': results[1]})
            for client in clients:
                assert error_code(query(client, 'CREATE TABLE prepared_key (id int)')) is None
                assert error_code(client.named_parse('ALTER TABLE prepared_key ADD PRIMARY KEY (id)', 'add_key')) is None
                client.sync()
                # Parse must not allocate the supporting relation or install enforcement.
                assert error_code(query(client, "SELECT 'prepared_key_pkey'::regclass")) == '42P01'
                assert error_code(client.named_bind('add_key')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(query(client, 'INSERT INTO prepared_key VALUES (1)')) is None
                assert error_code(query(client, 'CREATE TABLE prepared_write (id int)')) is None
                assert error_code(client.named_parse('INSERT INTO prepared_write VALUES ($1)', 'insert_key')) is None
                client.sync()
                assert error_code(query(client, 'ALTER TABLE prepared_write ADD PRIMARY KEY (id)')) is None
                for expected in [None, '23505']:
                    events = client.named_bind('insert_key', values=[b'1'])
                    assert error_code(events) is None, events
                    events = client.named_execute()
                    assert error_code(events) == expected, events
                    client.sync()
                assert error_code(query(client, 'ALTER TABLE prepared_write DROP CONSTRAINT prepared_write_pkey')) is None
                assert error_code(client.named_bind('insert_key', values=[b'1'])) is None
                events = client.named_execute()
                assert error_code(events) is None, events
                client.sync()
                assert rows(query(client, 'SELECT id FROM prepared_write ORDER BY id')) == [['1'], ['1']]
                assert error_code(query(client, 'INSERT INTO prepared_key VALUES (1)')) == '23505'
                assert error_code(client.named_parse('ALTER TABLE prepared_key DROP CONSTRAINT prepared_key_pkey', 'drop_key')) is None
                assert error_code(client.named_bind('drop_key')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(query(client, 'INSERT INTO prepared_key VALUES (1)')) is None
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return {'upstream_pass_credit': 0, 'comparisons': len(report), 'cases': report}


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
