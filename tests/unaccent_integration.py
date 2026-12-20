"""Live default unaccent SQL/wire behavior and durable installation checks."""
import json
import random
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from float8_cases import observe
from pg_trgm_reference import literal
from sequence_value_cases import named_parse, named_bind
from storage import ROOT, Server
from transaction_timeout_reference import reference

DESCRIPTION = ("SELECT coalesce(d.description,NULL) AS description FROM pg_description AS d "
               "JOIN pg_extension AS e ON d.objoid=e.oid WHERE e.extname='unaccent' "
               "AND d.classoid='pg_extension'::regclass AND d.objsubid=0")
IDENTITY = "SELECT oid FROM pg_extension WHERE extname='unaccent'"


def qualify():
    report = {'sql_cases': 0, 'wire_cases': 0, 'recovery': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def check(sql, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                report['sql_cases'] += 1
            check("SELECT unaccent('été')", '42883')
            check('BEGIN')
            check('CREATE EXTENSION unaccent WITH SCHEMA public')
            check("SELECT unaccent('Hôtel Æsir')")
            check(DESCRIPTION)
            check('ROLLBACK')
            check("SELECT coalesce(extname,NULL)::text FROM pg_extension WHERE extname='unaccent'")
            check('CREATE EXTENSION hstore')
            check('CREATE EXTENSION pg_trgm')
            check('CREATE EXTENSION unaccent')
            check('CREATE EXTENSION unaccent', '42710')
            check('CREATE EXTENSION IF NOT EXISTS unaccent')
            check("SELECT coalesce(extname,NULL)::text, coalesce(extversion,NULL) FROM pg_extension WHERE extname IN ('hstore','pg_trgm','unaccent') ORDER BY extname")
            check("SELECT 'unaccent'::regproc", '42725')
            check("SELECT unaccent(NULL), unaccent('été'::varchar), unaccent('Æsir'::name)")
            check('SELECT unaccent()', '42883')
            check('SELECT unaccent(1)', '42883')
            check("SELECT set_config('search_path','',false)")
            check("SELECT unaccent('été')", '42883')
            check("SELECT public.unaccent('été')")
            check("SELECT 'public.unaccent'::regproc", '42725')
            check("COMMENT ON EXTENSION unaccent IS 'new comment'")
            check(DESCRIPTION)
            check('BEGIN')
            check('COMMENT ON EXTENSION unaccent IS NULL')
            check(DESCRIPTION)
            check('ROLLBACK')
            check(DESCRIPTION)
            check('SET search_path=public')
            check("COMMENT ON EXTENSION unaccent IS ''")
            check(DESCRIPTION)
            check("COMMENT ON EXTENSION unaccent IS 'restored'")
            check('CREATE TABLE words (id int, word text)')
            check("INSERT INTO words VALUES (1,unaccent('été')), (2,unaccent('猫'))")
            check("SELECT coalesce(id,NULL) AS id, unaccent(word) FROM words ORDER BY id")
            check("SELECT coalesce(word,NULL) AS word FROM words WHERE unaccent(word)='ete'")
            rules = (ROOT / 'src/server/sql/unaccent_data/unaccent.rules').read_text().splitlines()
            texts = [line.split('\t')[0] for line in rules]
            texts += ['', 'foobar', 'ёлка', 'ЁЖИК', '˃˖˗˜', 'À', '℃℉', '℗', '1½', '〝', 'ℌ', '猫 😀']
            rng = random.Random(1871066)
            for _ in range(100):
                texts.append(''.join(rng.choice(texts[:2661] + ['a', ' ', '猫']) for _ in range(rng.randrange(50))))
            for text in texts:
                check(f'SELECT unaccent({literal(text)})')
            for value in ['Hôtel Æsir'.encode(), b'', None, '猫'.encode()]:
                for result in [0, 1]:
                    for parameter in [0, 1]:
                        case = ('SELECT unaccent($1)', [], [value], [parameter], [result])
                        assert observe(pg.port, *case) == observe(sq.port, *case), case
                        report['wire_cases'] += 1
            for sql, code in [("SELECT unaccent('unaccent','été')", '0A000'),
                              ('ALTER EXTENSION unaccent SET SCHEMA public', '42601'),
                              ('DROP EXTENSION unaccent', '42601')]:
                events = query(clients[1], sql)
                assert error_code(events) == code, (sql, events)
            check(DESCRIPTION)
            check("SELECT unaccent('été')")
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
        for checkpoint in [1, 10000]:
            root = base / f'recovery-{checkpoint}'
            server = Server(root, base, checkpoint=checkpoint)
            c = NamedClient(server.port)
            try:
                def ok(sql):
                    events = query(c, sql)
                    assert error_code(events) is None, (sql, events)
                    return events
                ok('CREATE TABLE sink (word text)')
                ok('BEGIN')
                ok('CREATE EXTENSION unaccent')
                for name, sql in [('stale', "SELECT unaccent('été')"),
                                  ('skipped', "SELECT true OR unaccent('été')='ete'"),
                                  ('stale_insert', "INSERT INTO sink VALUES (unaccent('été'))")]:
                    assert error_code(named_parse(c, name, sql)) is None
                    c.sync()
                old = rows(ok(IDENTITY))
                ok('ROLLBACK')
                for name in ['stale', 'skipped']:
                    events = named_bind(c, name)
                    if error_code(events) is None: events = c.execute()
                    assert error_code(events) == '42883', events
                    c.sync()
                ok('CREATE EXTENSION unaccent')
                current = rows(ok(IDENTITY))
                assert old != current
                for name in ['stale', 'skipped']:
                    events = named_bind(c, name)
                    if error_code(events) is None: events = c.execute()
                    assert error_code(events) is None, events
                    assert rows(events) == ([['ete']] if name == 'stale' else [['t']]), events
                    c.sync()
                events = named_bind(c, 'stale_insert')
                if error_code(events) is None: events = c.execute()
                assert error_code(events) == '42704', events
                c.sync()
                assert rows(ok('SELECT word FROM sink')) == []
                ok("COMMENT ON EXTENSION unaccent IS 'durable'")
                ok('CREATE EXTENSION hstore')
                ok('CREATE EXTENSION pg_trgm')
                ok("INSERT INTO sink VALUES (unaccent('Hôtel Æsir'))")
                ok('BEGIN')
                ok('COMMENT ON EXTENSION unaccent IS NULL')
                server.kill()
                c.close()
                server = Server(root, base, checkpoint=checkpoint)
                c = NamedClient(server.port)
                assert rows(ok(DESCRIPTION)) == [['durable']]
                assert rows(ok(IDENTITY)) == current
                assert rows(ok('SELECT word FROM sink')) == [['Hotel AEsir']]
                assert rows(ok("SELECT unaccent('été')")) == [['ete']]
                ok('COMMENT ON EXTENSION unaccent IS NULL')
                server.kill()
                c.close()
                server = Server(root, base, checkpoint=checkpoint)
                c = NamedClient(server.port)
                assert rows(ok(DESCRIPTION)) == []
                report['recovery'].append({'checkpoint': checkpoint, 'extension_oid': current, 'discarded_oid': old})
            finally:
                c.close()
                server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
