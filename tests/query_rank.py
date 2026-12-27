"""Compare single-term cover density with the pinned PostgreSQL reference."""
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

        stmt = "SELECT ts_rank_cd($1::tsvector, $2::tsquery, $3::int)"
        record('parse', client.parse(stmt))
        record('describe', client.describe('S'))
        for term in (b'basil', b'bas:*B', b'bare', b'unknown', None):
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
            with closing(Client(db.port)) as client:
                sql = "SELECT ts_rank_cd('cat:1 dog:2'::tsvector, 'cat & dog'::tsquery, 32)"
                assert error_code(query(client, sql)) == '0A000'
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'cover density observations matched PostgreSQL')


if __name__ == '__main__':
    main()
