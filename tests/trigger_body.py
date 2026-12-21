"""Compare the native body interpreter with actual PostgreSQL row triggers.

This qualifies an internal execution component, not Squeal SQL trigger support.
"""
import hashlib
import json
import os
import re
import subprocess
import tempfile
import tomllib
from pathlib import Path

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows as result_rows
from storage import ROOT
from transaction_timeout_reference import reference


def cases():
    bodies = [
        ('keep', 'BEGIN RETURN NEW; END'),
        ('skip', 'BEGIN RETURN NULL; END;'),
        ('raise', "BEGIN RAISE EXCEPTION 'blocked; arbitrary message'; END"),
        ('raise_format', "BEGIN RAISE '100%% done; $1'; END"),
        ('null_statement', 'BEGIN NULL; RETURN NEW; END'),
        ('missing_return', 'BEGIN NULL; END'),
        ('skip_one', 'BEGIN IF NEW.source = 1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('null_condition', 'BEGIN IF NULL THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('unknown_boolean', "BEGIN IF 'yes' THEN RETURN NULL; END IF; RETURN NEW; END"),
        ('invalid_boolean', "BEGIN IF 'invalid' THEN RETURN NULL; END IF; RETURN NEW; END"),
        ('cast', 'BEGIN IF NEW.source::bigint = 1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('failed_cast', "BEGIN IF NEW.source = 0 THEN RETURN NEW; END IF; IF NEW.label::int = 1 THEN RETURN NULL; END IF; RETURN NEW; END"),
        ('empty_block', 'BEGIN END'),
        ('dollar_message', 'BEGIN RAISE EXCEPTION $message$quoted \'text\'; $1$message$; END'),
        ('field_boolean', 'BEGIN IF NEW.flag THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('null_field', 'BEGIN IF NEW.source IS NULL THEN RETURN NULL; ELSE RETURN NEW; END IF; END'),
        ('elsif', "BEGIN IF NEW.source = 0 THEN RETURN NULL; ELSIF NEW.source = 1 THEN RETURN NEW; ELSE RAISE 'other'; END IF; END"),
        ('nested', 'BEGIN IF NEW.flag THEN BEGIN IF NEW.source < 2 THEN RETURN NULL; END IF; END; END IF; RETURN NEW; END'),
        ('and_or_not', 'BEGIN IF (NEW.source > 0 AND NEW.flag) OR NOT NEW.flag THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('text', "BEGIN IF NEW.label = 'one' THEN RETURN NULL; END IF; RETURN NEW; END"),
        ('quoted_field', 'BEGIN IF NEW."Mixed" = 1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('negative', 'BEGIN IF NEW.source = -1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('null_truth', 'BEGIN IF NEW.flag IS NOT TRUE THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('early_return', "BEGIN BEGIN RETURN NEW; END; RAISE 'unreachable'; END"),
        ('unreachable_field', 'BEGIN IF false THEN IF NEW.absent = 1 THEN RETURN NULL; END IF; END IF; RETURN NEW; END'),
        ('reached_field', 'BEGIN IF NEW.source = 0 THEN RETURN NEW; END IF; IF NEW.absent = 1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('branch_field', 'BEGIN IF NEW.flag THEN RETURN NEW; ELSIF NEW.absent = 1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('bad_expression_field', 'BEGIN IF false AND NEW.absent = 1 THEN RETURN NULL; END IF; RETURN NEW; END'),
        ('malformed_end', 'BEGIN RETURN NEW;'),
        ('malformed_return', 'BEGIN RETURN NEW END'),
        ('malformed_if', 'BEGIN IF true RETURN NEW; END IF; END'),
        ('malformed_format', "BEGIN RAISE 'missing %'; END"),
        ('trailing_syntax', 'BEGIN RETURN NEW; END;;'),
    ]
    dump = ROOT / 'evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql'
    declarations = re.findall(r'^CREATE FUNCTION .*?^\$\$;', dump.read_text(), re.M | re.S)
    assert len(declarations) == 8
    for i, declaration in enumerate(declarations):
        bodies.append((f'unchanged_dump_body_{i}', declaration.split('AS $$', 1)[1].rsplit('$$;', 1)[0]))
    return bodies, hashlib.sha256(dump.read_bytes()).hexdigest()


def literal(value):
    if value is None:
        return 'NULL'
    if isinstance(value, bool):
        return 'true' if value else 'false'
    if isinstance(value, str):
        return "'" + value.replace("'", "''") + "'"
    return str(value)


def qualify():
    bodies, dump_hash = cases()
    columns = [('source', 'int4'), ('label', 'text'), ('flag', 'bool'), ('Mixed', 'int4')]
    rows = [[None, None, None, None], [0, 'zero', False, 0], [1, 'one', True, 1],
            [2, 'two', True, 2], [-1, 'negative', None, -1]]
    records = []
    observations = []
    pin = tomllib.loads((ROOT / 'upstream.toml').read_text())['postgresql']
    manifest = json.loads((ROOT / '.cache/reference/manifest.json').read_text())
    assert manifest['version'] == pin['version'] and manifest['source_sha256'] == pin['source_sha256']
    for name in ['install/bin/postgres', 'install/bin/initdb']:
        assert hashlib.sha256((ROOT / '.cache/reference' / name).read_bytes()).hexdigest() == manifest['files'][name]
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        server = reference(base)
        client = Client(server.port)
        try:
            def run(sql):
                events = query(client, sql)
                observations.append({'sql': sql, 'events': events})
                return events

            def ok(sql):
                events = run(sql)
                assert error_code(events) is None, (sql, events)
                return events

            assert result_rows(ok('SHOW server_version_num')) == [['180007']]
            ok('CREATE TABLE items (source int, label text, flag bool, "Mixed" int)')
            for name, body in bodies:
                assert '$reference_body$' not in body
                events = run(f'CREATE FUNCTION candidate() RETURNS trigger LANGUAGE plpgsql AS $reference_body${body}$reference_body$')
                code = error_code(events)
                record = {'name': name, 'body': body, 'columns': columns, 'rows': rows,
                          'compile_code': code, 'outcomes': []}
                records.append(record)
                if code is not None:
                    continue
                ok('CREATE TRIGGER guard BEFORE INSERT ON items FOR EACH ROW EXECUTE FUNCTION candidate()')
                for row in rows:
                    events = run('INSERT INTO items VALUES (' + ','.join(map(literal, row)) + ')')
                    code = error_code(events)
                    if code is None:
                        tag = next(e['command'] for e in events if e['tag'] == 'C')
                        assert tag in ['INSERT 0 0', 'INSERT 0 1'], tag
                        record['outcomes'].append({'action': 'keep' if tag == 'INSERT 0 1' else 'skip', 'code': None})
                    else:
                        fields = next(e['fields'] for e in events if e['tag'] == 'E')
                        record['outcomes'].append({'action': None, 'code': code,
                                                   'message': fields['M'] if code in ['P0001', '2F005'] else None})
                ok('DROP TRIGGER guard ON items')
                ok('DROP FUNCTION candidate()')
        finally:
            client.close()
            server.kill()
        path = base / 'observations.json'
        path.write_text(json.dumps(records, indent=2))
        env = dict(os.environ, SQUEAL_TRIGGER_BODY_REFERENCE=str(path))
        subprocess.run(['cargo', 'test', '--bin', 'squeal', 'sql::plpgsql::tests::postgres_reference_cases',
                        '--', '--ignored', '--exact', '--nocapture'], cwd=ROOT, env=env, check=True)
    output = ROOT / 'evidence/runs/20261220-native-trigger-body'
    output.mkdir(parents=True, exist_ok=True)
    (output / 'reference-observations.json').write_text(json.dumps(observations, indent=2))
    (output / 'component-cases.json').write_text(json.dumps(records, indent=2))
    print(json.dumps({'component_cases': len(records),
                      'compile_error_comparisons': sum(r['compile_code'] is not None for r in records),
                      'invocation_comparisons': sum(len(r['outcomes']) for r in records),
                      'unchanged_dump_bodies': 8, 'dump_sha256': dump_hash,
                      'squeal_sql_trigger_support': False, 'upstream_pass_credit': 0}, indent=2))


if __name__ == '__main__':
    qualify()
