"""Compare integer SUM rows, result types and wire behavior with PostgreSQL."""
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
        if native:
            for sql in ['SELECT sum(1.5::numeric)', 'SELECT sum(1::float8)',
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
        print(len(expected), 'SUM comparisons matched PostgreSQL')


if __name__ == '__main__':
    main()
