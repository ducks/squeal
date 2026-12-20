"""Live native trigram SQL, wire identities and process recovery qualification."""
import json
import random
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from disabled_timeout import normalized
from extended_protocol_reference import Client
from search_path_reference import NamedClient, rows
from float8_cases import observe
from pg_trgm_reference import literal
from sequence_value_cases import named_parse, named_bind
from storage import ROOT, Server
from transaction_timeout_reference import reference

DESCRIPTION = ("SELECT coalesce(d.description,NULL) AS description FROM pg_description AS d "
               "JOIN pg_extension AS e ON d.objoid=e.oid WHERE e.extname='pg_trgm' "
               "AND d.classoid='pg_extension'::regclass AND d.objsubid=0")


def qualify():
    report = {'sql': [], 'wire_cases': 0, 'stale_identity_checks': 0, 'select_rebind_checks': 0, 'recovery': [], 'upstream_pass_credit': 0}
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
                report['sql'].append({'sql': sql, 'events': events})
            check("SELECT similarity('a','a')", '42883')
            check('BEGIN')
            check('CREATE EXTENSION pg_trgm WITH SCHEMA public')
            check("SELECT similarity('cat','cats'), show_trgm('cat'), similarity_dist('cat','cats')")
            check(DESCRIPTION)
            check('ROLLBACK')
            check("SELECT coalesce(extname,NULL)::text FROM pg_extension WHERE extname='pg_trgm'")
            check('CREATE EXTENSION hstore')
            check('CREATE EXTENSION pg_trgm')
            check('CREATE EXTENSION pg_trgm', '42710')
            check('CREATE EXTENSION IF NOT EXISTS pg_trgm')
            check("SELECT coalesce(extname,NULL)::text, coalesce(extversion,NULL) FROM pg_extension WHERE extname IN ('hstore','pg_trgm') ORDER BY extname")
            check("SELECT 'similarity'::regproc::text, 'show_trgm'::regproc::text, 'similarity_dist'::regproc::text")
            check("SELECT similarity(NULL,'cat'), show_trgm(NULL), similarity_dist('cat',NULL)")
            check("SELECT similarity('CAT'::varchar,'cat'::name)")
            check("SELECT similarity('a')", '42883')
            check("SELECT similarity(1,2)", '42883')
            check("SELECT set_config('search_path','',false)")
            check("SELECT similarity('a','a')", '42883')
            check("SELECT public.similarity('a','a'), 'public.similarity'::regproc::text")
            check("COMMENT ON EXTENSION pg_trgm IS 'new comment'")
            check(DESCRIPTION)
            check('BEGIN')
            check('COMMENT ON EXTENSION pg_trgm IS NULL')
            check(DESCRIPTION)
            check('ROLLBACK')
            check(DESCRIPTION)
            check('SET search_path=public')
            check("CREATE TABLE words (id int, word text, score real)")
            check("INSERT INTO words VALUES (1,'cat',similarity('cat','cats')), (2,'dog',similarity('dog','cats'))")
            check("SELECT coalesce(id,NULL) AS id, similarity(word,'cat'), score::text FROM words ORDER BY id")
            check("SELECT coalesce(word,NULL) AS word FROM words WHERE similarity(word,'cat') > 0.2 ORDER BY id")
            texts = ['', 'a', 'cat', 'cats', 'CAT cat', 'foo_bar', 'foo-bar', '123', 'café', 'a猫b', '猫', "can't"]
            rng = random.Random(1871064)
            for _ in range(100):
                texts.append(''.join(rng.choice('aAbB09 -_é猫') for _ in range(rng.randrange(100))))
            for text in texts:
                check(f'SELECT show_trgm({literal(text)}), similarity({literal(text)},\'cat\'), similarity_dist({literal(text)},\'cat\')')
            for sql, values in [('SELECT show_trgm($1)', [b'cat']),
                                ('SELECT similarity($1,$2)', [b'cat', b'cats']),
                                ('SELECT similarity_dist($1,$2)', [b'cat', b'cats']),
                                ('SELECT similarity($1,$2)', [None, b'cat'])]:
                for result in [0, 1]:
                    case = (sql, [], values, [], [result])
                    assert observe(pg.port, *case) == observe(sq.port, *case), case
                    report['wire_cases'] += 1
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
                ok('CREATE TABLE sink (score real)')
                ok('BEGIN')
                ok('CREATE EXTENSION pg_trgm')
                for name, sql in [('stale', "SELECT similarity('cat','cats')"), ('skipped', "SELECT true OR similarity('a','a')=1")]:
                    assert error_code(named_parse(c, name, sql)) is None
                    c.sync()
                assert error_code(named_parse(c, 'stale_insert', "INSERT INTO sink VALUES (similarity('cat','cats'))")) is None
                c.sync()
                old = rows(ok("SELECT 'similarity'::regproc::oid"))
                ok('ROLLBACK')
                for name in ['stale', 'skipped']:
                    events = named_bind(c, name)
                    if error_code(events) is None: events = c.execute()
                    assert error_code(events) == '42883', events
                    c.sync()
                ok('CREATE EXTENSION pg_trgm')
                current = rows(ok("SELECT 'similarity'::regproc::oid"))
                assert old != current
                for name in ['stale', 'skipped']:
                    events = named_bind(c, name)
                    if error_code(events) is None: events = c.execute()
                    assert error_code(events) is None, events
                    assert rows(events) == ([['0.5']] if name == 'stale' else [['t']]), events
                    c.sync()
                    report['select_rebind_checks'] += 1
                events = named_bind(c, 'stale_insert')
                if error_code(events) is None: events = c.execute()
                assert error_code(events) == '42704', events
                c.sync()
                assert rows(ok('SELECT score::text FROM sink')) == []
                report['stale_identity_checks'] += 1
                ok("COMMENT ON EXTENSION pg_trgm IS 'durable'")
                ok('CREATE EXTENSION hstore')
                ok("CREATE TABLE scores (score real)")
                ok("INSERT INTO scores VALUES (similarity('cat','cats'))")
                ok('BEGIN')
                ok('COMMENT ON EXTENSION pg_trgm IS NULL')
                server.kill()
                c.close()
                server = Server(root, base, checkpoint=checkpoint)
                c = NamedClient(server.port)
                assert rows(ok(DESCRIPTION)) == [['durable']]
                assert rows(ok("SELECT 'similarity'::regproc::oid")) == current
                assert rows(ok('SELECT score::text FROM scores')) == [['0.5']]
                assert rows(ok("SELECT similarity('cat','cats')")) == [['0.5']]
                ok('COMMENT ON EXTENSION pg_trgm IS NULL')
                server.kill()
                c.close()
                server = Server(root, base, checkpoint=checkpoint)
                c = NamedClient(server.port)
                assert rows(ok(DESCRIPTION)) == []
                report['recovery'].append({'checkpoint': checkpoint, 'function_oid': current, 'discarded_oid': old})
            finally:
                c.close()
                server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
