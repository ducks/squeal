"""Run captured trigger DDL on PostgreSQL only, with reduced table schemas."""
import argparse
import hashlib
import json
import re
import tempfile
import tomllib
from pathlib import Path

from copy_cases import copy, error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference

DUMP = ROOT / 'evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql'
DUMP_SHA256 = 'caae1fef020e9c2f9feb31870b9e0d6e834ad9f5b1fff9a0f345d742223fe688'
GUARDS = [
    ('category_settings', 'require_reply_approval', 'false'),
    ('category_settings', 'require_topic_approval', 'true'),
    ('discourse_rss_polling_rss_feeds', 'author', "''"),
    ('topic_timers', 'topic_id', '0'),
]


def observe(client, functions, triggers):
    cases = []

    def check(sql, expected=None, *, code=None, message=None, tag=None, data=None):
        if data is None:
            events = query(client, sql)
        else:
            events = copy(client, sql, data.encode(), chunk=1)
            sql = f'COPY {sql} FROM STDIN'
        assert error_code(events) == code, (sql, events)
        if expected is not None:
            assert rows(events) == expected, (sql, rows(events), expected)
        if message is not None:
            assert [e['fields']['M'] for e in events if e['tag'] == 'E'] == [message], (sql, events)
        if tag is not None:
            assert [e['command'] for e in events if e['tag'] == 'C'] == [tag], (sql, events)
        cases.append(dict(sql=sql, data=data, events=events))

    check('SHOW server_version_num', [['180007']])
    check('CREATE SCHEMA discourse_functions')
    for sql in functions:
        check(sql, tag='CREATE FUNCTION')
    check('CREATE TABLE category_settings (id bigint NOT NULL, require_reply_approval bool, require_topic_approval bool)')
    check('CREATE TABLE discourse_rss_polling_rss_feeds (id bigint NOT NULL, author varchar)')
    check('CREATE TABLE topic_timers (id int NOT NULL, topic_id int)')
    check('CREATE TABLE browser_pageview_events (id bigint NOT NULL, source smallint DEFAULT 2 NOT NULL)')

    # Existing rows distinguish UPDATE OF from an unconditional check of NEW.
    for seed, (table, column, value) in enumerate(GUARDS):
        check(f'INSERT INTO {table} (id,{column}) VALUES ({-seed},{value})')
    check('PREPARE visit(bigint, smallint) AS INSERT INTO browser_pageview_events VALUES ($1,$2)')
    check('EXECUTE visit(1,1)', tag='INSERT 0 1')
    check('BEGIN')
    check(triggers[0], tag='CREATE TRIGGER')
    check('ROLLBACK')
    for sql in triggers:
        check(sql, tag='CREATE TRIGGER')
    check("SELECT tgtype,tgenabled,count(*) FROM pg_trigger WHERE NOT tgisinternal GROUP BY 1,2",
          [['23', 'O', '5']])
    check(triggers[0], code='42710')

    for table, column, value in GUARDS:
        message = f'Discourse: {column} in {table} is readonly'
        check(f'UPDATE {table} SET id=id WHERE {column} IS NOT NULL', tag='UPDATE 1')
        check(f'UPDATE {table} SET {column}={column} WHERE {column} IS NOT NULL',
              code='P0001', message=message)
        check(f'INSERT INTO {table} (id,{column}) VALUES (2,NULL),(3,{value})',
              code='P0001', message=message)
        copy_value = value.strip("'")
        check(f'{table} (id,{column})', data=f"4\t\\N\n5\t{copy_value}\n",
              code='P0001', message=message)
        check(f'SELECT id FROM {table} WHERE id > 1', [])
        check(f'UPDATE {table} SET {column}=NULL WHERE {column} IS NOT NULL', tag='UPDATE 1')
    check('BEGIN')
    check('INSERT INTO category_settings VALUES (6,NULL,NULL)', tag='INSERT 0 1')
    check('INSERT INTO category_settings VALUES (7,true,true)', code='P0001',
          message='Discourse: require_reply_approval in category_settings is readonly')
    check('SELECT 1', code='25P02')
    check('ROLLBACK')
    check('SELECT id FROM category_settings WHERE id > 1', [])

    check('EXECUTE visit(2,1)', tag='INSERT 0 0')
    check('INSERT INTO browser_pageview_events (id) VALUES (3)', tag='INSERT 0 1')
    check('INSERT INTO browser_pageview_events VALUES (NULL,1),(4,2),(5,3)', tag='INSERT 0 2')
    check('INSERT INTO browser_pageview_events VALUES (6,2),(7,NULL)', code='23502')
    check('browser_pageview_events', data='8\t1\n9\t2\n10\t3\n', tag='COPY 2')
    check('UPDATE browser_pageview_events SET source=1 WHERE id=3', tag='UPDATE 0')
    check('UPDATE browser_pageview_events SET id=11 WHERE id=1', tag='UPDATE 1')
    retained = [['3', '2'], ['4', '2'], ['5', '3'], ['9', '2'], ['10', '3'], ['11', '1']]
    select = 'SELECT id,source FROM browser_pageview_events ORDER BY id'
    check(select, retained)

    # The original body retains both 2 and 3. A temporary replacement exposes
    # whether the WHEN clause actually invoked the function.
    function = 'discourse_functions.skip_piggyback_browser_pageview_events()'
    check(f'DROP FUNCTION {function}', code='2BP01')
    check('BEGIN')
    check(f'CREATE OR REPLACE FUNCTION {function} RETURNS trigger LANGUAGE plpgsql '
          'AS $$BEGIN RETURN NULL; END$$')
    check('EXECUTE visit(12,2)', tag='INSERT 0 0')
    check('EXECUTE visit(13,3)', tag='INSERT 0 1')
    check('ROLLBACK')
    check('BEGIN')
    check('EXECUTE visit(12,2)', tag='INSERT 0 1')
    check('DROP TRIGGER skip_piggyback_browser_pageview_events ON browser_pageview_events')
    check('EXECUTE visit(14,1)', tag='INSERT 0 1')
    check('ROLLBACK')
    check('EXECUTE visit(15,1)', tag='INSERT 0 0')
    check(select, retained)
    return cases


def qualify(dump):
    pin = tomllib.loads((ROOT / 'upstream.toml').read_text())['postgresql']
    base = ROOT / '.cache/reference'
    manifest = json.loads((base / 'manifest.json').read_text())
    for key in ['version', 'source_sha256']:
        assert manifest[key] == pin[key], key
    for binary in ['install/bin/postgres', 'install/bin/initdb']:
        assert hashlib.sha256((base / binary).read_bytes()).hexdigest() == manifest['files'][binary]
    data = dump.read_bytes()
    assert hashlib.sha256(data).hexdigest() == DUMP_SHA256
    text = data.decode()
    functions = re.findall(r'^CREATE FUNCTION .*?^\$\$;', text, re.M | re.S)
    triggers = re.findall(r'^CREATE TRIGGER .*?;$', text, re.M)
    assert len(functions) == 8 and len(triggers) == 5
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        pg = reference(Path(temporary))
        try:
            client = Client(pg.port)
            try:
                cases = observe(client, functions, triggers)
            finally:
                client.close()
        finally:
            pg.kill()
    return dict(engine=f"PostgreSQL {pin['version']}", dump_sha256=DUMP_SHA256,
                reference_only=True, squeal_pass_credit=0, upstream_pass_credit=0,
                observations=len(cases), cases=cases)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--dump', type=Path, default=DUMP)
    print(json.dumps(qualify(parser.parse_args().dump), indent=2))
