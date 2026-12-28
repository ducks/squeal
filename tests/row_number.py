"""Compare row_number over an empty window with PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            records.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('SELECT row_number() OVER ()')
        check('SELECT row_number()', '42809')
        check('SELECT row_number() OVER () AS n GROUP BY n', '42P20')
        check('SELECT row_number() OVER () GROUP BY 1', '42P20')
        check('SELECT pg_catalog.row_number() OVER () AS pos WHERE false')
        check('CREATE TABLE posts(id int, topic_id int, post_number int)')
        check('INSERT INTO posts VALUES (10,4,2),(11,1,1),(12,3,1),(13,2,1),(14,4,1)')
        page = 'SELECT id, topic_id FROM posts ORDER BY id DESC LIMIT 4 OFFSET 1'
        check(f'SELECT *, row_number() OVER () row_number FROM ({page}) xxx')
        check(f'SELECT id, row_number() OVER () a, row_number() OVER () b FROM ({page}) q '
              'WHERE id <> 12 OFFSET 1')
        check(f'SELECT id, row_number() OVER () AS n FROM ({page}) q ORDER BY id LIMIT 2 OFFSET 1')
        check(f'SELECT id, row_number() OVER () n FROM ({page}) q ORDER BY n DESC')
        check(f'SELECT * FROM (SELECT *, row_number() OVER () n FROM ({page}) q) r '
              'WHERE r.id <> 12 ORDER BY n')
        check('SELECT count(*), row_number() OVER () FROM posts WHERE false')
        check('SELECT row_number() OVER () UNION ALL SELECT row_number() OVER ()')
        check('SELECT row_number() OVER () FROM posts LIMIT 0')
        hits = ('SELECT topic_id AS id, min(post_number) post_number FROM posts '
                'GROUP BY topic_id ORDER BY topic_id DESC LIMIT 3')
        check('SELECT posts.*, x.row_number FROM posts JOIN '
              f'(SELECT *, row_number() over() row_number FROM ({hits}) xxx) x '
              'ON x.id=posts.topic_id AND x.post_number=posts.post_number ORDER BY x.row_number')
        sql = (f'SELECT id, row_number() OVER () AS n FROM ({page}) q '
               'WHERE id > $1 ORDER BY n OFFSET $2')
        record('parse', client.named_parse(sql, 'ordered'))
        record('describe', client.named_describe('ordered'))
        for params in [(b'10', b'0'), (b'9', b'2'), (b'12', b'0')]:
            record('bind', client.named_bind('ordered', values=params))
            record('execute', client.named_execute())
            client.sync()
        check('SELECT id, row_number() OVER (ORDER BY id DESC) n FROM posts ORDER BY n LIMIT 3')
        check('SELECT id, row_number() OVER (ORDER BY id) n FROM posts ORDER BY id DESC')
        if native:
            for window in ('(PARTITION BY topic_id)', '(ORDER BY id, topic_id)', '(ROWS CURRENT ROW)', 'w'):
                sql = f'SELECT row_number() OVER {window} FROM posts'
                assert error_code(query(client, sql)) == '0A000', sql
            sql = 'CREATE VIEW ranked AS SELECT row_number() OVER () FROM posts'
            assert error_code(query(client, sql)) == '0A000'
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-row-number-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, native=True)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'row_number observations matched PostgreSQL')


if __name__ == '__main__':
    main()
