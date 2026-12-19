"""Pinned PostgreSQL-only pg_trgm contract, not Squeal compatibility credit."""
import json
import random
import tempfile
from pathlib import Path
from copy_cases import query, error_code
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT
from transaction_timeout_reference import reference


def literal(text):
    return "'" + text.replace("'", "''") + "'"


def qualify():
    report = {'engine': 'PostgreSQL 18.7 reference only', 'squeal_pass_credit': 0, 'cases': []}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        server = reference(Path(temporary))
        client = Client(server.port)
        try:
            def check(sql, expected=None, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
                if expected is not None:
                    assert rows(events) == expected, (sql, events)
                report['cases'].append({'sql': sql, 'events': events})
                return rows(events)

            check('SELECT datctype FROM pg_database WHERE datname=current_database()', [['C']])
            check('SHOW server_encoding', [['UTF8']])
            check('BEGIN')
            check('CREATE EXTENSION pg_trgm WITH SCHEMA public')
            check("SELECT extversion FROM pg_extension WHERE extname='pg_trgm'", [['1.6']])
            check('ROLLBACK')
            check("SELECT extname FROM pg_extension WHERE extname='pg_trgm'", [])
            check('CREATE EXTENSION pg_trgm WITH SCHEMA public')
            check('CREATE EXTENSION pg_trgm', code='42710')
            check('CREATE EXTENSION IF NOT EXISTS pg_trgm')
            check("SELECT obj_description(oid, 'pg_extension') FROM pg_extension WHERE extname='pg_trgm'",
                  [['text similarity measurement and index searching based on trigrams']])
            check("SELECT pg_typeof(similarity('cat','cats'))::text, pg_typeof(show_trgm('cat'))::text",
                  [['real', 'text[]']])
            check("SELECT show_trgm('')::text, similarity('',''), '' <-> ''", [['{}', '0', '1']])
            check("SELECT similarity('cat','CAT'), similarity('cat','cat cat'), similarity('cat','dog')",
                  [['1', '1', '0']])
            check("SELECT show_trgm(NULL), similarity(NULL,'cat'), similarity('cat',NULL)", [[None, None, None]])
            texts = ['', 'a', 'ab', 'abc', 'cat', 'cats', 'CAT', 'cat cat', 'foo-bar', 'foo_bar',
                     'foo  bar', '123', "can't", '\tcat\n', '!!!', 'café', '猫', 'a猫b', 'İ', 'é é']
            for text in texts:
                check(f'SELECT show_trgm({literal(text)})::text')
            pairs = [('cat', 'cats'), ('word', 'two words'), ('words', 'two words'), ('cat', 'a cat b'),
                     ('abc', 'xabcx'), ('foo bar', 'bar foo'), ('café', 'cafe'), ('猫', '猫')]
            rng = random.Random(1871061)
            for _ in range(80):
                pairs.append(tuple(''.join(rng.choice('aAbB019 -_é猫') for _ in range(rng.randrange(20))) for _ in range(2)))
            for a, b in pairs:
                a, b = literal(a), literal(b)
                check(f'SELECT similarity({a},{b}), {a} <-> {b}, word_similarity({a},{b}), strict_word_similarity({a},{b})')
                check(f'SELECT similarity({a},{b}) = similarity({b},{a}), '
                      f'({a} <-> {b}) = (1::real - similarity({a},{b})), '
                      f'({a} <<-> {b}) = ({b} <->> {a}), '
                      f'({a} <<<-> {b}) = ({b} <->>> {a})', [['t', 't', 't', 't']])
            check('SHOW pg_trgm.similarity_threshold', [['0.3']])
            check('SHOW pg_trgm.word_similarity_threshold', [['0.6']])
            check('SHOW pg_trgm.strict_word_similarity_threshold', [['0.5']])
            check('BEGIN')
            check('SET LOCAL pg_trgm.similarity_threshold = 0')
            check("SELECT '' % '', 'cat' % 'dog'", [['t', 't']])
            check('ROLLBACK')
            check('SHOW pg_trgm.similarity_threshold', [['0.3']])
            check('SET pg_trgm.similarity_threshold = 1')
            check("SELECT 'cat' % 'cat', 'cat' % 'cats'", [['t', 'f']])
            check('SET pg_trgm.similarity_threshold = 1.1', code='22023')
            check('SET pg_trgm.similarity_threshold = -0.1', code='22023')
            check('RESET pg_trgm.similarity_threshold')
            check("SELECT set_config('search_path','',false)", [['']])
            check("SELECT similarity('a','a')", code='42883')
            check("SELECT public.similarity('a','a')", [['1']])
            check('SET search_path = public')
            check('CREATE TABLE trigram_rows (value text)')
            check("INSERT INTO trigram_rows VALUES ('cat'), ('cats'), ('dog')")
            check('CREATE INDEX trigram_rows_gin ON trigram_rows USING gin (value gin_trgm_ops)')
            check('CREATE INDEX trigram_rows_gist ON trigram_rows USING gist (value gist_trgm_ops)')
            check("SELECT value FROM trigram_rows WHERE value % 'cat' ORDER BY value", [['cat'], ['cats']])
            check('DROP EXTENSION pg_trgm', code='2BP01')
            check('BEGIN')
            check('DROP EXTENSION pg_trgm CASCADE')
            check("SELECT extname FROM pg_extension WHERE extname='pg_trgm'", [])
            check('ROLLBACK')
            check("SELECT similarity('cat','cat')", [['1']])
        finally:
            client.close()
            server.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
