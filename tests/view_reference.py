"""Pinned PostgreSQL view contract. No Squeal compatibility credit."""
import hashlib
import json
import re
import tarfile
import tempfile
import tomllib
from pathlib import Path
from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import ROOT
from transaction_timeout_reference import reference


def digest(data):
    return hashlib.sha256(data).hexdigest()


def qualify():
    pin = tomllib.loads((ROOT / 'upstream.toml').read_text())['postgresql']
    archive = ROOT / '.cache' / f"postgresql-{pin['version']}.tar.bz2"
    assert digest(archive.read_bytes()) == pin['source_sha256']
    report = {'engine': f"PostgreSQL {pin['version']} reference only", 'squeal_pass_credit': 0,
              'upstream_pass_credit': 0, 'source_hashes': {}, 'cases': []}
    manifest_path = ROOT / '.cache/reference/manifest.json'
    manifest = json.loads(manifest_path.read_text())
    assert manifest['version'] == pin['version'] and manifest['source_sha256'] == pin['source_sha256']
    report['reference_manifest_sha256'] = digest(manifest_path.read_bytes())
    for name in ['install/bin/postgres', 'install/bin/initdb']:
        actual = digest((ROOT / '.cache/reference' / name).read_bytes())
        assert actual == manifest['files'][name]
        report['source_hashes'][name] = actual
    with tarfile.open(archive, 'r:bz2') as tar:
        for name in ['src/backend/commands/view.c', 'src/backend/rewrite/rewriteDefine.c',
                     'src/backend/rewrite/rewriteHandler.c', 'src/backend/catalog/dependency.c']:
            data = tar.extractfile(pin['source_directory'] + '/' + name).read()
            assert data == (ROOT / '.cache/reference' / pin['source_directory'] / name).read_bytes()
            report['source_hashes'][name] = digest(data)
    dump = ROOT / 'evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql'
    text = dump.read_text()
    views = re.findall(r'^CREATE VIEW .*?;\n', text, re.M | re.S)
    assert len(views) == 1
    report['dump'] = {'sha256': digest(dump.read_bytes()), 'views': views}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = NamedClient(server.port)
        try:
            def check(sql, expected=None, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                if expected is not None:
                    assert rows(events) == expected, (sql, rows(events), expected)
                report['cases'].append({'sql': sql, 'events': events})
                return rows(events)

            check('SHOW server_version_num', [['180007']])
            check('CREATE TABLE source_rows (id int, label varchar(12), enabled boolean)')
            check("INSERT INTO source_rows VALUES (1,'first',true),(2,'hidden',false)")
            check('CREATE VIEW visible_rows AS SELECT id,label FROM source_rows WHERE enabled')
            identity = check("SELECT 'visible_rows'::regclass::oid")
            check("SELECT relkind FROM pg_class WHERE oid='visible_rows'::regclass", [['v']])
            check("SELECT attname,atttypid,atttypmod FROM pg_attribute WHERE attrelid='visible_rows'::regclass AND attnum>0 ORDER BY attnum", [['id', '23', '-1'], ['label', '1043', '16']])
            check('SELECT * FROM visible_rows ORDER BY id', [['1', 'first']])
            check("INSERT INTO source_rows VALUES (3,'later',true)")
            check('SELECT * FROM visible_rows ORDER BY id', [['1', 'first'], ['3', 'later']])
            check('CREATE VIEW nested_rows AS SELECT * FROM visible_rows')
            for sql, code in [
                ('CREATE VIEW visible_rows AS SELECT id FROM source_rows', '42P07'),
                ('CREATE VIEW missing_view AS SELECT id FROM absent', '42P01'),
                ('CREATE VIEW bad_column AS SELECT absent FROM source_rows', '42703'),
                ('CREATE VIEW duplicate_columns AS SELECT id,id FROM source_rows', '42701'),
                ('CREATE VIEW too_many (a,b,c) AS SELECT id,label FROM source_rows', '42601'),
                ('CREATE OR REPLACE VIEW visible_rows AS SELECT id FROM source_rows', '42P16'),
                ('CREATE OR REPLACE VIEW visible_rows AS SELECT id AS changed,label FROM source_rows', '42P16'),
                ('CREATE OR REPLACE VIEW visible_rows AS SELECT id::bigint,label FROM source_rows', '42P16'),
                ('CREATE OR REPLACE VIEW visible_rows AS SELECT id,label::varchar(15) FROM source_rows', '42P16'),
            ]:
                check(sql, code=code)
            check('CREATE VIEW named_columns (a,b) AS SELECT id,label FROM source_rows')
            check("CREATE VIEW literal_view AS SELECT NULL AS empty, 'text' AS label")
            check("SELECT attname,atttypid FROM pg_attribute WHERE attrelid='literal_view'::regclass AND attnum>0 ORDER BY attnum", [['empty', '25'], ['label', '25']])
            check("COMMENT ON VIEW visible_rows IS 'retained'")
            check('CREATE OR REPLACE VIEW visible_rows AS SELECT id,label,enabled FROM source_rows')
            check("SELECT 'visible_rows'::regclass::oid", identity)
            check("SELECT obj_description('visible_rows'::regclass,'pg_class')", [['retained']])
            check('SELECT * FROM nested_rows ORDER BY id', [['1', 'first'], ['2', 'hidden'], ['3', 'later']])
            check('BEGIN')
            check('CREATE OR REPLACE VIEW visible_rows AS SELECT id,label,enabled FROM source_rows WHERE false')
            check('SELECT * FROM nested_rows', [])
            check('ROLLBACK')
            check('SELECT id FROM nested_rows ORDER BY id', [['1'], ['2'], ['3']])
            for sql, code in [('DROP TABLE source_rows', '2BP01'), ('DROP VIEW visible_rows', '2BP01'),
                              ('DROP TABLE visible_rows', '42809'), ('DROP VIEW source_rows', '42809')]:
                check(sql, code=code)
            check('ALTER TABLE source_rows RENAME TO renamed_source')
            check('CREATE TABLE source_rows (id int, label text)')
            check("INSERT INTO source_rows VALUES (99,'replacement')")
            check('SELECT id FROM visible_rows ORDER BY id', [['1'], ['2'], ['3']])
            check("SET search_path=''")
            check('SELECT id FROM public.visible_rows ORDER BY id', [['1'], ['2'], ['3']])
            check('SET search_path=public')
            check('BEGIN')
            check('DROP VIEW nested_rows')
            check('ROLLBACK')
            check('SELECT id FROM nested_rows ORDER BY id', [['1'], ['2'], ['3']])
            check('DROP VIEW nested_rows')
            check('DROP VIEW visible_rows')
            check('CREATE VIEW visible_rows AS SELECT id FROM source_rows')
            assert check("SELECT 'visible_rows'::regclass::oid") != identity
            check("SELECT obj_description('visible_rows'::regclass,'pg_class')", [[None]])
            check('CREATE VIEW prepared_view AS SELECT id FROM source_rows')
            assert error_code(client.named_parse('SELECT * FROM prepared_view', 'read_view')) is None
            client.sync()
            check('CREATE OR REPLACE VIEW prepared_view AS SELECT id,label FROM source_rows')
            events = client.named_bind('read_view')
            assert error_code(events) == '0A000', events
            report['prepared_result_change'] = events
            client.sync()
            check('SELECT 1 = ANY(ARRAY[1,NULL]), 2 = ANY(ARRAY[1,NULL]), NULL::int = ANY(ARRAY[]::int[]), 1 = ANY(NULL::int[])', [['t', None, 'f', None]])
            for name in ['posts', 'topics', 'categories']:
                statement = re.search(r'^CREATE TABLE public\.' + name + r' \(.*?^\);', text, re.M | re.S)
                assert statement is not None, name
                check(statement.group())
            check(views[0])
            check('SELECT id FROM badge_posts', [])
            check("INSERT INTO categories (id,name,name_lower,color,slug,created_at,updated_at,user_id,allow_badges,read_restricted) VALUES (1,'public','public','fff','public','2026-01-01','2026-01-01',1,true,false)")
            check("INSERT INTO topics (id,title,created_at,updated_at,bumped_at,last_post_user_id,category_id,visible) VALUES (1,'topic','2026-01-01','2026-01-01','2026-01-01',1,1,true)")
            check("INSERT INTO posts (id,topic_id,post_number,raw,cooked,created_at,updated_at,last_version_at,post_type) VALUES (1,1,1,'body','body','2026-01-01','2026-01-01','2026-01-01',1),(2,1,2,'excluded','excluded','2026-01-01','2026-01-01','2026-01-01',4)")
            check('SELECT id FROM badge_posts ORDER BY id', [['1']])
            check('UPDATE categories SET read_restricted=true WHERE id=1')
            check('SELECT id FROM badge_posts', [])
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
