"""Live ordinary and unique index rows/SQLSTATE comparisons against pinned PostgreSQL."""
import json
import tempfile
from pathlib import Path
from copy_cases import query, error_code, copy
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def check():
    table = 'é' * 30
    column = 'ç' * 30
    clipped = 'é' * 14 + '_' + 'ç' * 14
    cases = [
        ('CREATE TABLE jobs (id int, active bool)', None),
        ('CREATE UNIQUE INDEX bad ON jobs (id) WHERE missing', '42703'),
        ('CREATE UNIQUE INDEX bad ON jobs (id) WHERE id', '42804'),
        ('CREATE UNIQUE INDEX bad ON jobs (id) WHERE CURRENT_TIMESTAMP IS NULL', '42P17'),
        ('INSERT INTO jobs VALUES (1,false),(1,false),(1,NULL),(1,true),(NULL,true),(NULL,true)', None),
        ('CREATE UNIQUE INDEX bad ON jobs (id) WHERE NOT active', '23505'),
        ('CREATE UNIQUE INDEX bad ON jobs (id) NULLS NOT DISTINCT WHERE active', '23505'),
        ("SELECT 'bad'::regclass", '42P01'),
        ('CREATE UNIQUE INDEX live_jobs ON jobs (id) WHERE active', None),
        ('CREATE UNIQUE INDEX unknown_jobs ON jobs (id) NULLS NOT DISTINCT WHERE active IS NULL', None),
        ('INSERT INTO jobs VALUES (1,false),(NULL,true),(NULL,NULL)', None),
        ('INSERT INTO jobs VALUES (NULL,NULL)', '23505'),
        ('INSERT INTO jobs VALUES (2,true),(1,true)', '23505'),
        ('INSERT INTO jobs VALUES (2,true),(2,false),(2,NULL)', None),
        ('BEGIN', None),
        ('DROP INDEX live_jobs', None),
        ('INSERT INTO jobs VALUES (1,true)', None),
        ('ROLLBACK', None),
        ('INSERT INTO jobs VALUES (1,true)', '23505'),
        ('SELECT id,active FROM jobs ORDER BY id,active', None),
        ('CREATE TABLE calls (parent_id bigint, child_id bigint)', None),
        ('CREATE UNIQUE INDEX ON calls USING btree (parent_id,child_id) WHERE (child_id IS NOT NULL)', None),
        ('INSERT INTO calls VALUES (1,NULL),(1,NULL),(1,2),(2,2)', None),
        ('INSERT INTO calls VALUES (1,2)', '23505'),
        ('CREATE TABLE covers (k int, v int, label text, meta json, addr inet, ids int[])', None),
        ("INSERT INTO covers VALUES (1,3,'z','1','10.1.2.3',NULL),(1,2,'a','2',NULL,'{}')", None),
        ('CREATE INDEX ON covers (k DESC) INCLUDE (v,label) WHERE v > 2', None),
        ("SELECT 'covers_k_v_label_idx'::regclass", None),
        ('CREATE INDEX ON covers (k) INCLUDE (v,v)', None),
        ("SELECT 'covers_k_v_v1_idx'::regclass", None),
        ('CREATE INDEX ON covers (k) INCLUDE (k)', None),
        ("SELECT 'covers_k_k1_idx'::regclass", None),
        ('CREATE INDEX covered ON covers (addr,k) INCLUDE (meta,ids)', None),
        ('CREATE INDEX invalid ON covers (k) INCLUDE (missing)', '42703'),
        ('CREATE INDEX invalid ON covers (k) INCLUDE (v DESC)', '42P17'),
        ('CREATE INDEX invalid ON covers (k) INCLUDE (v NULLS FIRST)', '42P17'),
        ('CREATE INDEX invalid ON covers (k) INCLUDE ((v+1))', '0A000'),
        ('CREATE INDEX invalid ON covers USING gin (ids) INCLUDE (v)', '0A000'),
        ('CREATE INDEX invalid ON covers (k) INCLUDE (' + ','.join(['v'] * 32) + ')', '54011'),
        ("SELECT 'invalid'::regclass", '42P01'),
        ('CREATE INDEX max_count ON covers (k) INCLUDE (' + ','.join(['v'] * 31) + ')', None),
        ('BEGIN', None),
        ('DROP INDEX covered', None),
        ('ROLLBACK', None),
        ("SELECT 'covered'::regclass", None),
        ('DROP TABLE covers', None),
        ("SELECT 'covered'::regclass", '42P01'),
        ('CREATE TABLE key_order (id bigint, ts timestamp, tags int[])', None),
        ("INSERT INTO key_order VALUES (1,NULL,NULL),(2,'2026-01-01',NULL)", None),
        ('CREATE INDEX ON key_order (ts DESC, id DESC) WHERE tags IS NULL', None),
        ("SELECT 'key_order_ts_id_idx'::regclass", None),
        ('CREATE INDEX ON key_order (ts NULLS FIRST, id DESC NULLS LAST)', None),
        ("SELECT 'key_order_ts_id_idx1'::regclass", None),
        ('CREATE INDEX invalid_order ON key_order (id ASC DESC)', '42601'),
        ('CREATE INDEX invalid_order ON key_order (id NULLS FIRST DESC)', '42601'),
        ('CREATE INDEX invalid_order ON key_order USING gin (tags ASC)', '0A000'),
        ('CREATE INDEX invalid_order ON key_order USING gin (tags NULLS FIRST)', '0A000'),
        ("SELECT 'invalid_order'::regclass", '42P01'),
        ('BEGIN', None),
        ('DROP INDEX key_order_ts_id_idx', None),
        ('ROLLBACK', None),
        ("SELECT 'key_order_ts_id_idx'::regclass", None),
        ('DROP TABLE key_order', None),
        ('CREATE TABLE audit (id int, status int, tokens int, feature varchar(20), state smallint, flags jsonb)', None),
        ("INSERT INTO audit VALUES (1,200,4,'abc',1,NULL),(2,NULL,NULL,NULL,2,'{}'),(3,504,0,'abc',NULL,NULL)", None),
        ('CREATE INDEX failed ON audit (id) WHERE status < 200 OR status > 299 OR (status IS NULL AND COALESCE(tokens,0) <= 0)', None),
        ('CREATE INDEX ON audit (feature,id) WHERE feature IS NOT NULL', None),
        ('CREATE INDEX pending ON audit (state,id) WHERE state = ANY (ARRAY[2,3])', None),
        ('CREATE INDEX flagged ON audit (id) WHERE flags IS NOT NULL', None),
        ("SELECT 'failed'::regclass, 'audit_feature_id_idx'::regclass, 'pending'::regclass", None),
        ('CREATE INDEX wrong ON audit (id) WHERE missing > 0', '42703'),
        ('CREATE INDEX wrong ON audit (id) WHERE status', '42804'),
        ('CREATE INDEX wrong ON audit (id) WHERE CURRENT_TIMESTAMP IS NULL', '42P17'),
        ("SELECT 'wrong'::regclass", '42P01'),
        ('BEGIN', None),
        ('DROP INDEX pending', None),
        ('ROLLBACK', None),
        ("SELECT 'pending'::regclass", None),
        ("INSERT INTO audit VALUES (4,500,0,'abc',3,'{}'),(4,NULL,1,NULL,NULL,NULL)", None),
        ('SELECT id,status FROM audit ORDER BY id,status', None),
        ('DROP TABLE audit', None),
        ("SELECT 'failed'::regclass", '42P01'),
        ('CREATE TABLE lists (id int, ids bigint[])', None),
        ("INSERT INTO lists VALUES (1,'{4,4,NULL}'),(2,'{}'),(3,NULL)", None),
        ('CREATE INDEX ON lists USING gin (ids)', None),
        ("SELECT 'lists_ids_idx'::regclass", None),
        ('CREATE UNIQUE INDEX ON lists USING gin (ids)', '0A000'),
        ('CREATE INDEX ON lists USING gin (id)', '42704'),
        ('CREATE INDEX lists_ids_idx ON lists USING gin (ids)', '42P07'),
        ('CREATE INDEX missing_ids ON lists USING gin (missing)', '42703'),
        ('CREATE UNIQUE INDEX lists_key ON lists (id)', None),
        ("INSERT INTO lists VALUES (4,'{1}'),(1,'{2}')", '23505'),
        ("INSERT INTO lists VALUES (5,'{{4,-1},{4,-1}}')", None),
        ('SELECT * FROM lists ORDER BY id', None),
        ('BEGIN', None),
        ('DROP INDEX lists_ids_idx', None),
        ('ROLLBACK', None),
        ("CREATE VIEW list_ref AS SELECT 'lists_ids_idx'::regclass AS idx", None),
        ('DROP INDEX lists_ids_idx', '2BP01'),
        ('DROP VIEW list_ref', None),
        ('DROP INDEX lists_ids_idx', None),
        ('CREATE INDEX lists_ids_idx ON public.lists USING gin (ids)', None),
        ('DROP TABLE lists', None),
        ("SELECT 'lists_ids_idx'::regclass", '42P01'),
        ('CREATE TABLE clicks (link int, enabled boolean, id bigint)', None),
        ('INSERT INTO clicks VALUES (1,true,1),(1,true,2),(NULL,false,3)', None),
        ('CREATE INDEX by_link ON public.clicks USING btree (link)', None),
        ('CREATE INDEX ON clicks (enabled,link)', None),
        ("SELECT 'by_link'::regclass, 'clicks_enabled_link_idx'::regclass", None),
        ('CREATE UNIQUE INDEX by_link ON clicks (id)', '42P07'),
        ('CREATE UNIQUE INDEX click_id ON clicks (id)', None),
        ('INSERT INTO clicks VALUES (1,true,4),(NULL,false,5)', None),
        ('INSERT INTO clicks VALUES (1,true,6),(1,true,1)', '23505'),
        ('SELECT * FROM clicks ORDER BY id', None),
        ('BEGIN', None),
        ('DROP INDEX by_link', None),
        ('ROLLBACK', None),
        ("CREATE VIEW click_ref AS SELECT 'by_link'::regclass AS idx", None),
        ('DROP INDEX by_link', '2BP01'),
        ('DROP TABLE clicks', '2BP01'),
        ('DROP VIEW click_ref', None),
        ('DROP INDEX by_link', None),
        ('DROP TABLE clicks', None),
        ("SELECT 'clicks_enabled_link_idx'::regclass", '42P01'),
        ('CREATE TABLE auto_keys (a int, a1 int)', None),
        ('CREATE TABLE auto_keys_a_idx (id int)', None),
        ('BEGIN', None),
        ('CREATE UNIQUE INDEX ON public.auto_keys USING btree (a)', None),
        ("SELECT 'auto_keys_a_idx1'::regclass", None),
        ('ROLLBACK', None),
        ("SELECT 'auto_keys_a_idx1'::regclass", '42P01'),
        ('CREATE UNIQUE INDEX ON auto_keys (a)', None),
        ('CREATE UNIQUE INDEX ON auto_keys (a) NULLS NOT DISTINCT', None),
        ("SELECT 'auto_keys_a_idx1'::regclass, 'auto_keys_a_idx2'::regclass", None),
        ('INSERT INTO auto_keys VALUES (NULL,1),(NULL,2)', '23505'),
        ('DROP INDEX auto_keys_a_idx2', None),
        ('INSERT INTO auto_keys VALUES (NULL,1),(NULL,2)', None),
        ('CREATE UNIQUE INDEX ON auto_keys (a,a1,a)', None),
        ("SELECT 'auto_keys_a_a1_a2_idx'::regclass", None),
        (f'CREATE TABLE "{table}" ("{column}" int)', None),
        (f'CREATE UNIQUE INDEX ON "{table}" ("{column}")', None),
        (f"""SELECT '"{clipped}_idx"'::regclass""", None),
        ('CREATE TABLE indexed (a int,b int)', None),
        ('INSERT INTO indexed VALUES (1,NULL),(1,NULL),(NULL,2),(NULL,2)', None),
        ('CREATE UNIQUE INDEX indexed_pair ON indexed USING btree (a,b)', None),
        ('INSERT INTO indexed VALUES (1,2)', None),
        ('INSERT INTO indexed VALUES (3,4),(1,2)', '23505'),
        ('SELECT * FROM indexed ORDER BY a,b', None),
        ('CREATE UNIQUE INDEX indexed_nnd ON indexed (a,b) NULLS NOT DISTINCT', '23505'),
        ("SELECT 'indexed_nnd'::regclass", '42P01'),
        ('BEGIN', None),
        ('DROP INDEX indexed_pair', None),
        ('INSERT INTO indexed VALUES (1,2)', None),
        ('ROLLBACK', None),
        ('INSERT INTO indexed VALUES (1,2)', '23505'),
        ('CREATE TABLE indexed_pair (id int)', '42P07'),
        ('CREATE UNIQUE INDEX indexed_pair ON indexed (b)', '42P07'),
        ('CREATE UNIQUE INDEX missing_column ON indexed (missing)', '42703'),
        ('CREATE TABLE null_keys (a int,b int)', None),
        ('CREATE UNIQUE INDEX equal_nulls ON null_keys (a,b) NULLS NOT DISTINCT', None),
        ('INSERT INTO null_keys VALUES (1,NULL),(2,NULL)', None),
        ('INSERT INTO null_keys VALUES (1,NULL)', '23505'),
        ('CREATE UNIQUE INDEX first_column ON null_keys (a)', None),
        ('INSERT INTO null_keys VALUES (1,3)', '23505'),
        ('DROP INDEX first_column', None),
        ('INSERT INTO null_keys VALUES (1,3)', None),
        ('CREATE TABLE repeated (a int)', None),
        ('CREATE UNIQUE INDEX repeated_key ON repeated (a,a)', None),
        ('INSERT INTO repeated VALUES (1),(NULL),(NULL)', None),
        ('INSERT INTO repeated VALUES (1)', '23505'),
        ('CREATE TABLE json_index (v json)', None),
        ("INSERT INTO json_index VALUES ('1'),('1')", None),
        ('CREATE UNIQUE INDEX json_key ON json_index (v)', '42704'),
        ("CREATE VIEW index_reference AS SELECT 'indexed_pair'::regclass AS idx", None),
        ('DROP INDEX indexed_pair', '2BP01'),
        ('DROP TABLE indexed', '2BP01'),
        ('DROP VIEW index_reference', None),
        ('DROP TABLE indexed', None),
        ("SELECT 'indexed_pair'::regclass", '42P01'),
        ('CREATE TABLE primary_table (id int)', None),
        ('ALTER TABLE primary_table ADD PRIMARY KEY (id)', None),
        ('DROP INDEX primary_table_pkey', '2BP01'),
        ('DROP INDEX primary_table', '42809'),
    ]
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        results = []
        try:
            for sql, code in cases:
                actual = []
                for client in clients:
                    events = query(client, sql)
                    actual.append(dict(sqlstate=error_code(events), rows=rows(events)))
                assert all(result['sqlstate'] == code for result in actual), (sql, actual)
                assert actual[0] == actual[1], (sql, actual)
                results.append(dict(sql=sql, result=actual[1]))
            for client in clients:
                assert error_code(query(client, 'CREATE TABLE scoped (id int)')) is None
                assert error_code(client.named_parse('INSERT INTO scoped VALUES ($1)', 'scoped_insert')) is None
                client.sync()
                assert error_code(query(client, 'CREATE UNIQUE INDEX ON scoped (id) WHERE id > 0')) is None
                for value, code in [(b'0', None), (b'0', None), (b'1', None), (b'1', '23505')]:
                    assert error_code(client.named_bind('scoped_insert', values=[value])) is None
                    assert error_code(client.named_execute()) == code
                    client.sync()
                assert error_code(copy(client, 'scoped', b'0\n2\n2\n', chunk=1)) == '23505'
                assert error_code(copy(client, 'scoped', b'0\n2\n', chunk=1)) is None
                assert rows(query(client, 'SELECT id FROM scoped ORDER BY id')) == [['0']] * 3 + [['1'], ['2']]
                assert error_code(query(client, 'CREATE TABLE covering_copy (id int, label text)')) is None
                sql = 'CREATE INDEX ON covering_copy (id DESC) INCLUDE (label) WHERE id > 0'
                assert error_code(client.named_parse(sql, 'covering')) is None
                assert error_code(client.named_bind('covering')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(copy(client, 'covering_copy', b'1\tz\n1\ta\n0\tx\n', chunk=1)) is None
                assert error_code(copy(client, 'covering_copy', b'2\tb\nbad\tc\n', chunk=1)) == '22P02'
                assert rows(query(client, 'SELECT label FROM covering_copy ORDER BY label')) == [['a'], ['x'], ['z']]
                assert error_code(query(client, 'CREATE TABLE filtered (id int)')) is None
                assert error_code(client.named_parse('CREATE INDEX ON filtered (id) WHERE -id > 0', 'partial')) is None
                assert error_code(client.named_bind('partial')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(copy(client, 'filtered', b'-2\n1\n', chunk=1)) is None
                assert error_code(copy(client, 'filtered', b'-3\n-2147483648\n', chunk=1)) == '22003'
                assert rows(query(client, 'SELECT id FROM filtered ORDER BY id')) == [['-2'], ['1']]
                assert error_code(query(client, 'CREATE TABLE groups_copy (ids int[])')) is None
                assert error_code(client.named_parse('CREATE INDEX ON groups_copy USING gin (ids)', 'gin_idx')) is None
                assert error_code(client.named_bind('gin_idx')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(copy(client, 'groups_copy', b'{1,1,NULL}\n{}\n\\N\n', chunk=1)) is None
                assert rows(query(client, 'SELECT ids FROM groups_copy ORDER BY ids')) == [['{}'], ['{1,1,NULL}'], [None]]
                assert error_code(query(client, 'CREATE TABLE copied_index (id int)')) is None
                assert error_code(client.named_parse('CREATE INDEX ON copied_index (id)', 'ordinary')) is None
                assert error_code(client.named_bind('ordinary')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(copy(client, 'copied_index', b'2\n2\n1\n', chunk=1)) is None
                assert rows(query(client, 'SELECT id FROM copied_index ORDER BY id')) == [['1'], ['2'], ['2']]
                assert error_code(query(client, 'CREATE TABLE prepared_index (id int)')) is None
                assert error_code(client.named_parse('INSERT INTO prepared_index VALUES ($1)', 'insert_row')) is None
                client.sync()
                assert error_code(client.named_parse('CREATE UNIQUE INDEX prepared_unique ON prepared_index (id)', 'create_index')) is None
                client.sync()
                assert error_code(query(client, "SELECT 'prepared_unique'::regclass")) == '42P01'
                assert error_code(client.named_bind('create_index')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                for code in [None, '23505']:
                    assert error_code(client.named_bind('insert_row', values=[b'1'])) is None
                    events = client.named_execute()
                    assert error_code(events) == code, events
                    client.sync()
                assert error_code(copy(client, 'prepared_index', b'2\n2\n', chunk=1)) == '23505'
                assert rows(query(client, 'SELECT id FROM prepared_index ORDER BY id')) == [['1']]
                assert error_code(query(client, 'BEGIN')) is None
                assert error_code(copy(client, 'prepared_index', b'2\n')) is None
                assert error_code(copy(client, 'prepared_index', b'1\n')) == '23505'
                assert error_code(query(client, 'SELECT 1')) == '25P02'
                assert error_code(query(client, 'ROLLBACK')) is None
                assert rows(query(client, 'SELECT id FROM prepared_index ORDER BY id')) == [['1']]
                assert error_code(client.named_parse('DROP INDEX prepared_unique', 'drop_index')) is None
                assert error_code(client.named_bind('drop_index')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert error_code(client.named_bind('insert_row', values=[b'1'])) is None
                assert error_code(client.named_execute()) is None
                client.sync()
                assert rows(query(client, 'SELECT id FROM prepared_index ORDER BY id')) == [['1'], ['1']]
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return dict(comparisons=len(results), upstream_pass_credit=0, cases=results)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
