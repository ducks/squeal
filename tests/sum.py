"""Compare COUNT, integer MIN, MAX and SUM rows, result types and wire behavior with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events), code))

        check('SELECT sum(1), pg_catalog.sum(1::smallint), sum(1::bigint)')
        check('SELECT SUM(NULL::integer), sum(NULL::bigint), 10')
        check('CREATE TABLE stats (id int, small_count smallint, topic_count int, big_count bigint)')
        check('SELECT sum(topic_count), sum(big_count) FROM stats')
        check('SELECT count(*) = 0 AS empty, sum(id) >= 0 FROM stats')
        check('INSERT INTO stats VALUES (1,32767,2147483647,9223372036854775807),'
              '(2,1,1,1),(3,NULL,NULL,NULL),(4,-2,-7,-8)')
        check('SELECT sum(small_count), sum(topic_count), sum(big_count) FROM stats WHERE id < 3')
        check('SELECT sum(big_count), sum(topic_count) FROM stats WHERE id = 3')
        check('SELECT sum(topic_count) FROM stats WHERE id > 99')
        check('SELECT sum(topic_count) FROM stats WHERE id > 99 LIMIT 0')
        check('SELECT sum(topic_count) FROM stats WHERE id > 99 OFFSET 1')
        check('SELECT sum(topic_count) FROM stats LIMIT 1')
        check('SELECT DISTINCT sum(small_count) FROM stats ORDER BY 1')
        check('SELECT SUM(s.topic_count) AS sum_topic_count FROM stats s ORDER BY sum_topic_count DESC')
        check('SELECT sum(small_count), sum(small_count) FROM stats ORDER BY sum(small_count)')
        check('SELECT 1 FROM stats ORDER BY sum(topic_count)')
        check('SELECT sum(coalesce(topic_count, 2)) FROM stats')
        check('SELECT 2 < count(*), min(id) <> max(id), sum(id) <= 10 FROM stats')
        check('SELECT id, count(id) = id FROM stats GROUP BY id ORDER BY id')
        check('SELECT id = count(*) FROM stats', '42803')
        check('SELECT count(*) > 1 FROM stats GROUP BY 1', '42803')
        check('CREATE TABLE tags (id int)')
        check('INSERT INTO tags VALUES (1),(1),(2),(8)')
        check('SELECT SUM(s.topic_count) AS sum_topic_count FROM tags t '
              'JOIN stats s ON t.id = s.id WHERE s.topic_count > 0 ORDER BY sum_topic_count DESC')
        check('SELECT sum(topic_count) FROM stats WHERE sum(id) > 0', '42803')
        check('SELECT sum(sum(topic_count)) FROM stats', '42803')
        check('SELECT id, sum(topic_count) FROM stats', '42803')
        check('SELECT sum(topic_count) FROM stats ORDER BY id', '42803')
        check('SELECT sum(true)', '42883')
        check('SELECT sum(NULL)', '42725')
        for sql, oid, value in [
            ('SELECT sum($1) FROM stats', 23, b'2147483647'),
            ('SELECT sum($1) FROM stats', 20, b'-9223372036854775808'),
            ('SELECT sum(topic_count) FROM stats WHERE id > $1', 23, b'2'),
            ('SELECT sum($1::integer) FROM stats', 0, b'7'),
        ]:
            results.append((sql, _conversation(client, sql, oid, value, 0, 1)))
        check('SELECT count(*), pg_catalog.count(*), count(NULL), count(1)')
        check('SELECT count(*), count(id), sum(id) FROM stats WHERE id > 99')
        check('SELECT count(*), count(topic_count), count(*), sum(topic_count) FROM stats')
        check('SELECT count(*) FROM stats OFFSET 1')
        check('SELECT count(*) FROM stats LIMIT 0')
        check('SELECT id, count(*) AS n FROM tags GROUP BY id ORDER BY n DESC, id')
        check('SELECT id FROM tags GROUP BY id ORDER BY count(*) DESC, id')
        check('SELECT t.id, count(*), count(s.id), sum(s.id) FROM tags t '
              'LEFT JOIN stats s ON s.id = t.id GROUP BY t.id ORDER BY t.id')
        check('SELECT count(*) FROM (SELECT id FROM tags UNION SELECT id FROM stats) AS ids')
        check('SELECT id FROM stats WHERE id IN (SELECT count(*) FROM tags)')
        check('SELECT count() FROM stats', '42809')
        check('SELECT count(*, id) FROM stats', '42601')
        check('SELECT count(count(*)) FROM stats', '42803')
        check('SELECT count(*) FROM stats WHERE count(*) > 1', '42803')
        check('SELECT id, count(*) FROM stats', '42803')
        check('CREATE TABLE posts (topic_id int, post_number int, post_type int, deleted_at timestamp)')
        check("INSERT INTO posts VALUES (5,1,1,NULL),(5,2,2,NULL),(5,1,4,NULL),"
              "(5,1,2,'2026-01-01'),(6,1,1,NULL)")
        check('SELECT COUNT(*) FROM "posts" WHERE "posts"."deleted_at" IS NULL AND '
              '"posts"."topic_id" = 5 AND "posts"."post_type" IN (1, 2, 3) AND (post_number <= 1)')
        sql = 'SELECT count(*), count(topic_count) FROM stats WHERE id > $1'
        results.append((sql, _conversation(client, sql, 23, b'2', 0, 1)))
        check('SELECT MAX("posts"."post_number") FROM "posts" WHERE "posts"."deleted_at" IS NULL '
              'AND "posts"."topic_id" = 5 AND "posts"."post_type" IN (1, 2, 3)')
        check('SELECT max(small_count), max(topic_count), pg_catalog.max(big_count) FROM stats')
        check('SELECT max(small_count), count(*), sum(small_count) FROM stats WHERE id > 2')
        check('SELECT max(big_count) FROM stats WHERE id > 4')
        check('SELECT max(big_count) FROM stats WHERE id = 3')
        check('SELECT max(id), count(*), sum(id) FROM tags GROUP BY id ORDER BY max(id) DESC')
        check('SELECT max(count(*)) FROM stats', '42803')
        check('SELECT id FROM stats WHERE max(id) > 1', '42803')
        sql = 'SELECT max($1::bigint) FROM stats'
        results.append((sql, _conversation(client, sql, 0, b'-9223372036854775808', 0, 1)))
        check('SELECT min(small_count), min(topic_count), pg_catalog.min(big_count), max(big_count) FROM stats')
        check('SELECT min(big_count) FROM stats WHERE id = 3')
        check('SELECT min(big_count) FROM stats WHERE id > 4')
        check('SELECT min(id), max(id), count(*) FROM tags GROUP BY id ORDER BY min(id)')
        check('SELECT min(sum(id)) FROM tags', '42803')
        check('SELECT id FROM tags WHERE min(id)>1', '42803')
        sql = 'SELECT min($1::bigint) FROM stats'
        results.append((sql, _conversation(client, sql, 0, b'-9223372036854775808', 0, 1)))
        if native:
            for sql in ['SELECT sum(1.5::numeric)', 'SELECT sum(1::float8)',
                        'SELECT min(1::numeric)', 'SELECT max(1::numeric)',
                        'CREATE VIEW counts AS SELECT count(*) FROM stats',
                        'CREATE VIEW totals AS SELECT sum(topic_count) FROM stats']:
                assert error_code(query(client, sql)) == '0A000', sql
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sum-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'SUM, COUNT, MIN and MAX comparisons matched PostgreSQL')


if __name__ == '__main__':
    main()
