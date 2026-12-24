"""Compare the implemented named-key DDL and write path with PostgreSQL."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code, copy, frames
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
        ('CREATE TABLE json_key (v json)', None),
        ("INSERT INTO json_key VALUES ('1'),('1')", None),
        ('ALTER TABLE json_key ADD PRIMARY KEY (v)', '42704'),
        ('CREATE TABLE json_null_key (v json)', None),
        ('INSERT INTO json_null_key VALUES (NULL)', None),
        ('ALTER TABLE json_null_key ADD PRIMARY KEY (v)', '42704'),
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
    for i, (ty, first, equal, distinct) in enumerate([
        ('float8', "'NaN'", "'NaN'", '1'),
        ('float4', "'-0'", '0', '1'),
        ('numeric(5,2)', '1.004', '1.00', '1.01'),
        ('jsonb', "'{\"a\":1}'", "'{\"a\":1.0}'", "'{\"a\":2}'"),
        ('int[]', "'{1,2}'", "'[1:2]={1,2}'", "'{2,1}'"),
        ('inet', "'2001:db8::1'", "'2001:0db8:0:0:0:0:0:1'", "'2001:db8::2'"),
        ('timestamptz', "'2026-01-01 00:00:00+00'", "'2025-12-31 19:00:00-05'", "'2026-01-02 00:00:00+00'"),
        ('bytea', "'\\x6162'", "'ab'", "'ac'"),
    ]):
        name = f'typed_key_{i}'
        cases.extend([
            (f'CREATE TABLE {name} (v {ty})', None),
            (f'ALTER TABLE {name} ADD PRIMARY KEY (v)', None),
            (f'INSERT INTO {name} VALUES ({first})', None),
            (f'INSERT INTO {name} VALUES ({equal})', '23505'),
            (f'INSERT INTO {name} VALUES ({distinct})', None),
        ])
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
            copy_results = []
            for client in clients:
                assert error_code(query(client, 'CREATE TABLE copy_keys (a int,b int)')) is None
                assert error_code(query(client, 'ALTER TABLE copy_keys ADD PRIMARY KEY (a,b)')) is None
                events = copy(client, 'copy_keys', b'1\t1\n1\t2\n', chunk=1)
                assert error_code(events) is None, events
                copy_results.append(frames(events))
                for data, code in [(b'2\t1\n1\t1\n', '23505'),
                                   (b'2\t1\n2\t1\n', '23505'),
                                   (b'2\t1\n\\N\t3\n', '23502')]:
                    events = copy(client, 'copy_keys', data, chunk=1)
                    assert error_code(events) == code, events
                    assert rows(query(client, 'SELECT * FROM copy_keys ORDER BY a,b')) == [['1', '1'], ['1', '2']]
                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(copy(client, 'copy_keys', b'2\t1\n')) is None
                assert error_code(copy(client, 'copy_keys', b'1\t1\n')) == '23505'
                assert error_code(query(client, 'SELECT * FROM copy_keys')) == '25P02'
                assert error_code(query(client, 'ROLLBACK')) is None
                assert rows(query(client, 'SELECT * FROM copy_keys ORDER BY a,b')) == [['1', '1'], ['1', '2']]
                assert error_code(copy(client, 'copy_keys', b'2\t1\n')) is None
            assert copy_results[0] == copy_results[1], copy_results
            for client in clients:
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
