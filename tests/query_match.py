"""Compare search predicates and ranked result sets with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(name, events):
            assert error_code(events) is None, (name, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((name, fields, rows(events),
                            [e['body_hex'] for e in events if e['tag'] in ('t', 'C')]))

        def check(sql):
            record(sql, query(client, sql))

        check('CREATE TABLE docs (id int, data tsvector)')
        check("""INSERT INTO docs VALUES
              (1, 'garden:1A,4B gardener:5D basil:8C'), (2, 'gardening:7 garden:2C'),
              (3, 'bare garden'), (4, NULL), (5, ''), (6, 'flower:1A')""")
        for literal in ('garden', 'garden:A', 'garden:CD', 'garden:*B', 'gar:*',
                        'garden:*D', 'garden & basil', 'garden & flower', '', 'bare:C'):
            check(f"SELECT id, data @@ '{literal}'::tsquery, '{literal}'::tsquery @@ data FROM docs ORDER BY id")
        for term in ('Gardens', 'the', 'the & growing', 'garden:*ABCD', 'running & basil:*D',
                     "''growing'':*AB", 'gardens & gardens', ''):
            for config in ('simple', 'english'):
                check(f"SELECT to_tsquery('{config}', '{term}')")
        check("SELECT ts_rank_cd('a:1 b:2'::tsvector, 'a <-> b'::tsquery, 0)")
        check("SELECT 'a:1 b:2'::tsvector @@ 'a <-> (b | x <-> c)'::tsquery")
        check("SELECT strip('x:1 y:2'), ts_delete('x:1 y:2', 'y'), array_to_tsvector(ARRAY['b','a','a'])")
        check("SELECT * FROM unnest('alpha:1,2B beta'::tsvector)")
        check("SELECT tsvectorin(tsvectorout('ocean:2A'::tsvector)), "
              "setweight('salt:1 fresh:2', 'b', '{salt}'), ts_filter('red:3A,5B', '{a}')")
        check("SELECT 'salt:1 sea:2'::tsvector @@ '(salt | sand <-> dune) <-> sea'")
        check("SELECT 0|32, 8|32, -1|2, NULL::int|32, to_tsquery('english',NULL)")
        check("SELECT to_tsvector('english','Small gardens') @@ to_tsquery('english','gardens')")
        check("SELECT id FROM docs WHERE data @@ 'garden' ORDER BY id")
        term = r"REGEXP_REPLACE(TO_TSQUERY('english', '''garden'':*ABCD')::text, '<->|<\d+>', '&', 'g')::tsquery"
        check(f"SELECT id, ts_rank_cd(data,{term},0|32) AS score FROM docs WHERE data @@ {term} ORDER BY score DESC, id")
        for words in ('two words', 'the small gardens', 'small and large gardens',
                      'growing a small synthetic community garden', 'the a an',
                      '"community garden"', 'garden garden', 'basil and the shade'):
            for config in ('english', 'simple'):
                check(f"SELECT to_tsquery('{config}', '''{words}'':*AB')")
        for phrase in ('garden <-> gardener', 'gar:* <-> gar:*D', 'garden:A <3> garden:B',
                       'garden <0> garden', 'garden <3> garden <4> basil',
                       'garden <3> garden <3> basil', 'garden <-> bare', 'bare <-> garden',
                       'basil <-> garden', 'garden:* <3> basil:C', 'garden <7> basil'):
            check(f"SELECT id, data @@ '{phrase}'::tsquery FROM docs ORDER BY id")
        for phrase in ('garden <-> the <-> shade', 'the <-> garden', 'garden <2> the <3> basil'):
            check(f"SELECT to_tsquery('english','{phrase}')")
        for doc in ('small garden', 'garden small', 'small green garden', 'small and gardens',
                    'small green gardens grow', 'growing small gardens', 'small small gardens'):
            for words in ('small garden', 'small and garden', 'small garden grow', 'small small'):
                check(f"SELECT to_tsvector('english','{doc}') @@ to_tsquery('english', '''{words}'':*')")
        for words in ('garden basil', 'basil garden', '"garden basil"'):
            rewritten = term.replace("garden", words)
            check(f"SELECT id, ts_rank_cd(data,{rewritten},32) AS score FROM docs "
                  f"WHERE data @@ {rewritten} ORDER BY score DESC, id")
        stmt = "SELECT id FROM docs WHERE data @@ to_tsquery('simple',$1) ORDER BY id"
        record('parse', client.named_parse(stmt, 'search'))
        record('describe', client.named_describe('search'))
        for term in (b'gar:*', b'flower', b'basil:C', b"'garden gardener'", b'garden <7> basil'):
            record('bind', client.named_bind('search', values=(term,)))
            record('execute', client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-match-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
            with closing(NamedClient(server.port)) as client:
                for sql in ["SELECT to_tsquery('english','''two words'' & test')",
                            "SELECT to_tsquery('english','garden & ''the shade''')",
                            "SELECT to_tsquery('german','wort')"]:
                    assert error_code(query(client, sql)) == '0A000', sql
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'search observations matched PostgreSQL')


if __name__ == '__main__':
    main()
