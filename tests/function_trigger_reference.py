"""Pinned PostgreSQL function/trigger contract. No Squeal pass credit."""
import hashlib
import json
import re
import tarfile
import tempfile
import tomllib
from pathlib import Path
from copy_cases import query, error_code, copy
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference


def digest(data):
    return hashlib.sha256(data).hexdigest()


def qualify():
    pin = tomllib.loads((ROOT / 'upstream.toml').read_text())['postgresql']
    archive = ROOT / '.cache' / f"postgresql-{pin['version']}.tar.bz2"
    assert digest(archive.read_bytes()) == pin['source_sha256']
    source_files = ['src/backend/commands/functioncmds.c', 'src/backend/commands/trigger.c',
                    'src/backend/parser/scan.l', 'src/pl/plpgsql/src/pl_comp.c',
                    'src/pl/plpgsql/src/pl_exec.c', 'src/pl/plpgsql/src/pl_gram.y']
    report = {'engine': f"PostgreSQL {pin['version']}", 'squeal_pass_credit': 0,
              'upstream_pass_credit': 0, 'source_hashes': {}, 'cases': []}
    manifest_path = ROOT / '.cache/reference/manifest.json'
    manifest = json.loads(manifest_path.read_text())
    assert manifest['version'] == pin['version'] and manifest['source_sha256'] == pin['source_sha256']
    report['reference_manifest_sha256'] = digest(manifest_path.read_bytes())
    for name in ['install/bin/postgres', 'install/bin/initdb']:
        actual = digest((ROOT / '.cache/reference' / name).read_bytes())
        assert actual == manifest['files'][name], name
        report['source_hashes'][name] = actual
    with tarfile.open(archive, 'r:bz2') as tar:
        for name in source_files:
            data = tar.extractfile(pin['source_directory'] + '/' + name).read()
            assert data == (ROOT / '.cache/reference' / pin['source_directory'] / name).read_bytes()
            report['source_hashes'][name] = digest(data)
    dump = ROOT / 'evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql'
    text = dump.read_text()
    functions = re.findall(r'^CREATE FUNCTION .*?^\$\$;', text, re.M | re.S)
    triggers = re.findall(r'^CREATE TRIGGER .*?;$', text, re.M)
    report['dump'] = {'sha256': digest(dump.read_bytes()), 'functions': functions, 'triggers': triggers}
    assert len(functions) == 8 and len(triggers) == 5
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def check(sql, expected=None, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                if expected is not None:
                    assert rows(events) == expected, (sql, rows(events), expected)
                report['cases'].append({'sql': sql, 'events': events})
                return rows(events)

            check('SHOW server_version_num', [['180007']])
            check('SHOW check_function_bodies', [['on']])
            check('CREATE SCHEMA routines')
            check("CREATE FUNCTION missing.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$", code='3F000')
            check('BEGIN')
            check("CREATE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'blocked row'; END$$")
            old = check("SELECT oid FROM pg_proc WHERE pronamespace='routines'::regnamespace AND proname='guard'")
            check('ROLLBACK')
            check("SELECT proname FROM pg_proc WHERE pronamespace='routines'::regnamespace", [])
            check("CREATE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $body$BEGIN RAISE EXCEPTION 'blocked row'; END$body$")
            current = check("SELECT oid FROM pg_proc WHERE pronamespace='routines'::regnamespace AND proname='guard'")
            assert old != current
            check("SELECT prorettype,provolatile,proisstrict,prosecdef,proparallel,prokind FROM pg_proc WHERE pronamespace='routines'::regnamespace AND proname='guard'", [['2279', 'v', 'f', 'f', 'u', 'f']])
            check("SELECT 'routines.guard'::regproc::oid", current)
            check('SELECT routines.guard()', code='0A000')
            check("CREATE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$", code='42723')
            check('CREATE TABLE items (id int NOT NULL, gated int, source int)')
            check('CREATE TRIGGER guard BEFORE INSERT OR UPDATE OF gated ON items FOR EACH ROW WHEN (NEW.gated IS NOT NULL) EXECUTE FUNCTION routines.guard()')
            check("SELECT tgname,tgtype,tgnargs,tgenabled FROM pg_trigger WHERE tgrelid='items'::regclass AND NOT tgisinternal", [['guard', '23', '0', 'O']])
            check('INSERT INTO items VALUES(1,NULL,0)')
            check('INSERT INTO items VALUES(2,1,0)', code='P0001')
            check('INSERT INTO items VALUES(3,NULL,0),(4,1,0)', code='P0001')
            check('SELECT id FROM items ORDER BY id', [['1']])
            check('BEGIN')
            check('INSERT INTO items VALUES(5,NULL,0)')
            check('INSERT INTO items VALUES(6,1,0)', code='P0001')
            check('SELECT id FROM items', code='25P02')
            check('ROLLBACK')
            check('SELECT id FROM items ORDER BY id', [['1']])
            check("CREATE OR REPLACE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RETURN NEW; END$$")
            check("SELECT oid FROM pg_proc WHERE pronamespace='routines'::regnamespace AND proname='guard'", current)
            check('INSERT INTO items VALUES(7,1,0)')
            check('BEGIN')
            check("CREATE OR REPLACE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'temporary'; END$$")
            check('ROLLBACK')
            check('INSERT INTO items VALUES(8,1,0)')
            check('DROP FUNCTION routines.guard()', code='2BP01')
            check("CREATE FUNCTION routines.skip() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN IF NEW.source = 1 THEN RETURN NULL; END IF; RETURN NEW; END;$$")
            check('CREATE TRIGGER a_skip BEFORE INSERT ON items FOR EACH ROW WHEN (NEW.source = ANY (ARRAY[1,2])) EXECUTE FUNCTION routines.skip()')
            check("CREATE OR REPLACE FUNCTION routines.guard() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'blocked row'; END$$")
            check('INSERT INTO items VALUES(NULL,1,1)')
            check('INSERT INTO items VALUES(9,1,1),(10,NULL,2),(11,NULL,3)')
            check('SELECT id FROM items ORDER BY id', [['1'], ['7'], ['8'], ['10'], ['11']])
            events = copy(client, 'items', b'12\t1\t1\n13\t\\N\t2\n')
            assert error_code(events) is None, events
            assert [e['command'] for e in events if e['tag'] == 'C'] == ['COPY 1'], events
            report['cases'].append({'copy': 'items', 'data': '12\t1\t1\n13\t\\N\t2\n', 'events': events})
            events = copy(client, 'items', b'14\t\\N\t0\n15\t1\t0\n')
            assert error_code(events) == 'P0001', events
            report['cases'].append({'copy': 'items', 'data': '14\t\\N\t0\n15\t1\t0\n', 'events': events})
            check('SELECT id FROM items ORDER BY id', [['1'], ['7'], ['8'], ['10'], ['11'], ['13']])
            check('UPDATE items SET gated=NULL WHERE id=1')
            check('UPDATE items SET gated=1 WHERE id=1', code='P0001')
            check('UPDATE items SET source=9 WHERE id=7')
            check('CREATE SEQUENCE attempt_ids')
            check("CREATE TABLE generated (id bigint DEFAULT nextval('attempt_ids'), source int)")
            check('CREATE TRIGGER a_skip BEFORE INSERT ON generated FOR EACH ROW EXECUTE FUNCTION routines.skip()')
            check('CREATE TRIGGER z_guard BEFORE INSERT ON generated FOR EACH ROW WHEN (NEW.source=3) EXECUTE FUNCTION routines.guard()')
            check('INSERT INTO generated(source) VALUES(1)')
            check('SELECT * FROM generated', [])
            check('SELECT last_value FROM attempt_ids', [['1']])
            check('INSERT INTO generated(source) VALUES(2)')
            check('SELECT * FROM generated', [['2', '2']])
            check('INSERT INTO generated(source) VALUES(0),(3)', code='P0001')
            check('SELECT * FROM generated', [['2', '2']])
            check('SELECT last_value FROM attempt_ids', [['4']])
            check('INSERT INTO generated(source) VALUES(3),(2)', code='P0001')
            check('SELECT last_value FROM attempt_ids', [['5']])
            check('INSERT INTO generated(source) VALUES(NULL)')
            check('SELECT * FROM generated ORDER BY id', [['2', '2'], ['6', None]])
            check('CREATE TABLE null_when (source int)')
            check('CREATE TRIGGER guarded BEFORE INSERT ON null_when FOR EACH ROW WHEN (NEW.source = ANY (ARRAY[1,2])) EXECUTE FUNCTION routines.guard()')
            check('INSERT INTO null_when VALUES(NULL)')
            check('SELECT * FROM null_when', [[None]])
            check('INSERT INTO null_when VALUES(1)', code='P0001')
            check("CREATE FUNCTION routines.broken() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN BOGUS; END$$", code='42601')
            check('SET check_function_bodies=off')
            check("CREATE FUNCTION routines.broken() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN BOGUS; END$$")
            check('CREATE TABLE broken_rows (id int)')
            check('CREATE TRIGGER broken BEFORE INSERT ON broken_rows FOR EACH ROW EXECUTE FUNCTION routines.broken()')
            check('INSERT INTO broken_rows VALUES(1)', code='42601')
            check('SELECT * FROM broken_rows', [])
            check('SET check_function_bodies=on')
            check("CREATE FUNCTION routines.missing_field() RETURNS trigger LANGUAGE plpgsql AS $$BEGIN IF NEW.unknown_field=1 THEN RETURN NULL; END IF; RETURN NEW; END$$")
            check('CREATE TABLE field_rows (id int)')
            check('CREATE TRIGGER unknown_field BEFORE INSERT ON field_rows FOR EACH ROW EXECUTE FUNCTION routines.missing_field()')
            check('INSERT INTO field_rows VALUES(1)', code='42703')
            check('CREATE TRIGGER bad_when BEFORE INSERT ON field_rows FOR EACH ROW WHEN (NEW.unknown_field=1) EXECUTE FUNCTION routines.skip()', code='42703')
            check('CREATE SCHEMA discourse_functions')
            for sql in functions:
                check(sql)
            check("SELECT count(*) FROM pg_proc WHERE pronamespace='discourse_functions'::regnamespace", [['8']])
            check('DROP FUNCTION routines.guard() CASCADE')
            check("SELECT tgname FROM pg_trigger WHERE tgrelid='items'::regclass AND NOT tgisinternal ORDER BY tgname", [['a_skip']])
            check('INSERT INTO items VALUES(16,1,0)')
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
