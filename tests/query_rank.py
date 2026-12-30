"""Compare frequency and cover density with the pinned PostgreSQL reference."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(Client(port)) as client:
        def record(name, events):
            assert error_code(events) is None, (name, events)
            result = []
            for event in events:
                if event['tag'] == 'T':
                    result.append([(c['name'], c['oid'], c['length'], c['modifier'], c['format'])
                                   for c in event['columns']])
                elif event['tag'] in ('D', 'C', 't'):
                    result.append(event['body_hex'])
            records.append((name, result))

        def check(sql):
            record(sql, query(client, sql))

        vector = 'bare basil:1A,5C,9 basilisk:1B,7C,12D garden:2A,13'
        for mask in range(64):
            check(f"SELECT ts_rank_cd('{vector}'::tsvector, 'bas:*'::tsquery, {mask})")
            check(f"SELECT ts_rank_cd('{vector}'::tsvector, 'bas:* & garden'::tsquery, {mask})")
        for terms in ('basil & garden', 'garden & basil', 'garden & bas:*AC', 'bare & garden',
                      'basil & missing', 'basil:A & basil:C', 'bas:*B & basil:D', 'bas:*B & bas:*D',
                      'bas:* & basil & basilisk', 'bas:* & basil', 'basil & basil',
                      'basil:A & basil:A & garden', 'bas:* & bas:* & garden',
                      'basil:B & garden', 'garden:A & basil:AD & basilisk:BC'):
            check(f"SELECT ts_rank_cd('{vector}'::tsvector, '{terms}'::tsquery, 32)")
        for data in ('a:1A,2D,3C,5B,6A b:4B,7A c:2A,8A',
                     'a:1A,3A,5A,7A b:2D,4D,6D c:1,2,3,4,5,6,7',
                     'a:1 b:1 c:1', 'a:1,8 b:3,6 c:4,5', 'a:1 b:100 c:900',
                     'a:16383 b:16383C c:16383A', 'a b:2 c:3'):
            for term in ('a & b', 'c & a & b', 'a:A & b & c', 'b & a & b'):
                check(f"SELECT ts_rank_cd('{data}'::tsvector, '{term}'::tsquery, 0), "
                      f"ts_rank_cd('{data}'::tsvector, '{term}'::tsquery, 4)")
        for term in ('basil | garden', 'bas:* | garden', 'garden <3> basil', 'basil <1> garden'):
            check(f"SELECT ts_rank_cd('{vector}'::tsvector, '{term}')")
        check("SELECT ts_rank('blue:1 red:2'::tsvector, 'blue & red'), "
              "ts_rank('blue:1 red:2'::tsvector, 'blue | red')")
        repeated = ' & '.join(['bas:*'] * 256)
        check(f"SELECT ts_rank_cd('{vector}'::tsvector, '{repeated}'::tsquery, 32)")
        check("SELECT ts_rank_cd(to_tsvector('english','Basil garden near summer gardens'), "
              "to_tsquery('english','bas:*ABCD & garden:*ABCD'), 0|32)")
        for term in ('', 'bare', 'bas', 'basil', 'basil:A', 'basil:CD', 'basil:B',
                     'basil:*ABCD', 'bas:*C', 'bas:*DB', 'gard:*A', 'unknown'):
            check(f"SELECT ts_rank_cd('{vector}'::tsvector, '{term}'::tsquery, 32)")
        for data in ('', 'basil', 'basil:1A', 'basil:16383B', 'bas:4A basil:4D'):
            check(f"SELECT ts_rank_cd('{data}'::tsvector, 'bas:*'::tsquery, 4)")
        check("SELECT ts_rank_cd(NULL::tsvector, 'bas'::tsquery, 0), "
              "ts_rank_cd('bas:1'::tsvector, NULL::tsquery, 0), "
              "ts_rank_cd('bas:1'::tsvector, 'bas'::tsquery, NULL::int)")
        check("CREATE TABLE ranked_posts (id int, data tsvector)")
        check("INSERT INTO ranked_posts VALUES (1, 'basil:9C,14'), (2, 'basil:1A'), "
              "(3, 'basil:12'), (4, 'garden:4B')")
        check("SELECT id, ts_rank_cd(data, 'bas:*ABCD'::tsquery, 32) AS score "
              "FROM ranked_posts ORDER BY score DESC, id")

        check("INSERT INTO ranked_posts VALUES (5, 'basil:2 garden:3'), "
              "(6, 'basil:2 garden:19'), (7, 'basil:2 garden:3,8 basilisk:7A')")
        check("SELECT id, ts_rank_cd(data, 'bas:*ABCD & garden'::tsquery, 32) AS score "
              "FROM ranked_posts ORDER BY score DESC, id")

        stmt = "SELECT ts_rank_cd($1::tsvector, $2::tsquery, $3::int)"
        record('parse', client.parse(stmt))
        record('describe', client.describe('S'))
        for term in (b'basil', b'bas:*B', b'bare', b'unknown', b'basil & garden', b'bas:* & basil:A', None):
            record(('bind', term), client.bind((vector.encode(), term, b'32'), results=(1,)))
            record(('binary', term), client.execute())
            client.sync()
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-rank-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'cover density observations matched PostgreSQL')


if __name__ == '__main__':
    main()
