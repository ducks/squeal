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
        check("SELECT 0|32, 8|32, -1|2, NULL::int|32, to_tsquery('english',NULL)")
        check("SELECT to_tsvector('english','Small gardens') @@ to_tsquery('english','gardens')")
        check("SELECT id FROM docs WHERE data @@ 'garden' ORDER BY id")
        term = r"REGEXP_REPLACE(TO_TSQUERY('english', '''garden'':*ABCD')::text, '<->|<\d+>', '&', 'g')::tsquery"
        check(f"SELECT id, ts_rank_cd(data,{term},0|32) AS score FROM docs WHERE data @@ {term} ORDER BY score DESC, id")
        stmt = "SELECT id FROM docs WHERE data @@ to_tsquery('simple',$1) ORDER BY id"
        record('parse', client.named_parse(stmt, 'search'))
        record('describe', client.named_describe('search'))
        for term in (b'gar:*', b'flower', b'basil:C'):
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
                for sql in ["SELECT to_tsquery('english','''two words''')",
                            "SELECT to_tsquery('german','wort')"]:
                    assert error_code(query(client, sql)) == '0A000', sql
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'search observations matched PostgreSQL')


if __name__ == '__main__':
    main()
