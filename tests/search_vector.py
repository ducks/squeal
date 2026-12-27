"""Compare plain search vectors, concatenation and ranked fields against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def ranked(config, fields):
    return ' || '.join(
        f"setweight(to_tsvector('{config}', COALESCE('{text}', '')), '{weight}')"
        for weight, text in zip('ABCD', fields, strict=True)
    )


USER = ranked('simple', ['squeal_member', 'synthetic capture member', '', ''])
POST = ranked('english', [
    'Growing a small synthetic community garden', 'Capture Garden', 'basil',
    'A second row of basil would give our community garden more shade this summer. '
    'Plot d4ee129c44f8bd2c47a4ae82.',
])


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql[:500], events[:2])
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, [] if code else fields, rows(events), code, [e['command'] for e in events if e['tag'] == 'C']))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            for text in [
                'café cafés naïve Résumé', 'CAFÉ Straße 雪 東京', 'hello—world… déjà-vu',
                'hello🌱 café😊', 'don’t we’re', 'well-known gardens', 'salt-and-pepper',
                'green-gardens', 'a-b-c', 'x-12 3-4 32-bit', 'C++ C# @garden #tag',
                'hello...world', '2026-04-02', 'x+y 20+30', '¡hola! «été»',
                'café', '中文搜索', 'привет мир', 'foo-bar12 12a-b3 2fa-code',
                '12.3 1.2.3 .5 -3.25', 'foo--bar end- -test +hi', 'café-au-lait',
                '', '   ', 'no not all the and', 'alpha, beta! Alpha? ALPHA.',
                "Don''t count the chickens", 'a_b_123 c4d 42 123abc 123ABC',
                'the quick brown foxes are jumping over a sleeping dog',
                'apples Apples GREAT garden gardening', 'aardvark ' * 270,
            ]:
                for config in ['simple', 'english']:
                    check(f"SELECT to_tsvector('{config}', '{text}')")
            check("SELECT pg_catalog.to_tsvector('pg_catalog.english', 'Posters posted posts')")
            check("SELECT to_tsvector('simple', NULL::text), to_tsvector(NULL, 'words')")
            check("SELECT setweight(NULL::tsvector, 'A'), setweight('cat:1', NULL)")
            check("SELECT setweight('cat:2'::tsvector, 'X')", '22023')
            check("SELECT 'setweight'::regproc", '42725')
            check("SELECT 'to_tsvector'::regproc", '42725')
            check("SELECT 3624::regproc, 3745::regproc")
            for weight in 'ABCDabcd':
                check(f"SELECT setweight('bare cat:1,2A dog:3C,4D'::tsvector, '{weight}')")
            check("SELECT NULL::tsvector || 'abc:2'::tsvector")
            check("SELECT 'abc:1A def:22C'::tsvector || 'abc:2,5B'::tsvector")
            check("SELECT 'abc bare'::tsvector || 'abc:3'::tsvector")
            check("SELECT 'abc:16382'::tsvector || 'abc:4B,5C def:3'::tsvector")
            check("SELECT to_tsvector('english', 'the dogs are') || to_tsvector('english', 'a cat')")
            check("SELECT " + USER)
            check("SELECT " + POST)
            check("CREATE TABLE weighted (id int, body varchar, data tsvector)")
            check("CREATE INDEX by_vector ON weighted USING gin (data)")
            check(f"INSERT INTO weighted VALUES (1, 'English plurals', {USER}), (2, 'basil', {POST})")
            check("BEGIN")
            check("UPDATE weighted SET data=setweight(to_tsvector('english', body), 'C') RETURNING data")
            check("ROLLBACK")
            stmt = "SELECT setweight(to_tsvector('english',$1),$2)"
            record('parse', client.named_parse(stmt, 'weighted'))
            record('describe', client.named_describe('weighted'))
            record('bind', client.named_bind('weighted', values=(b'new gardens', b'B')))
            record('execute', client.named_execute())
            client.sync()
        check("SELECT id, data FROM weighted ORDER BY id")
    return results


def main():
    dictionary = ROOT / 'src/server/sql/tsvector/english.stop'
    assert dictionary.read_bytes() == (
        ROOT / '.cache/postgresql-18.7/src/backend/snowball/stopwords/english.stop'
    ).read_bytes()
    with tempfile.TemporaryDirectory(prefix='squeal-search-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                db = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(db.port, restart))
                    if restart:
                        with closing(NamedClient(db.port)) as client:
                            for sql in ["SELECT to_tsvector('german', 'words')",
                                        "SELECT to_tsvector('simple', 'site.test/path')"]:
                                assert error_code(query(client, sql)) == '0A000'
                finally:
                    db.kill()
            for a, b in zip(expected, actual, strict=True):
                assert a == b, (a[0][:500], a[1:], b[1:])
            print(layout, len(expected), 'search vector observations matched PostgreSQL')


if __name__ == '__main__':
    main()
