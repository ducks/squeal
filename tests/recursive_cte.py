"""Probe recursive common table expressions against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('CREATE TABLE categories(id integer, parent_category_id integer)')
        check('INSERT INTO categories VALUES (4,NULL),(2,4),(2,4),(3,4),(6,2),(6,3),(4,6),(8,8)')
        tree = """WITH RECURSIVE subcategories AS (
          SELECT 4 id, 1 depth
          UNION
          SELECT categories.id, (subcategories.depth + 1) depth
          FROM categories
          JOIN subcategories ON subcategories.id = categories.parent_category_id
          WHERE subcategories.depth < 2
        ) SELECT id FROM subcategories"""
        check(tree)
        check(tree.replace('< 2', '< 4') + ' ORDER BY id')
        check(tree.replace('UNION', 'UNION ALL').replace('< 2', '< 4') + ' ORDER BY id')
        check('WITH RECURSIVE reach(n) AS (SELECT 4 UNION SELECT c.id FROM reach r '
              'JOIN categories c ON c.parent_category_id=r.n) SELECT * FROM reach ORDER BY n')
        check('WITH RECURSIVE seq(n) AS (SELECT 1 WHERE false UNION ALL SELECT n+1 FROM seq) '
              'SELECT count(*) FROM seq')
        check('WITH RECURSIVE t(n) AS (SELECT NULL::int UNION SELECT n FROM t) SELECT n FROM t')
        check('WITH RECURSIVE t(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM t WHERE x<6) '
              'SELECT q.x val FROM t q WHERE q.x>2 ORDER BY val DESC LIMIT 2')
        check('SELECT 1 + 2 result, 1::smallint + 2::smallint, 4 + 5::bigint, NULL::int + 1')
        check('WITH RECURSIVE t(n) AS (SELECT 1 UNION SELECT n,n FROM t) SELECT * FROM t','42601')
        check('WITH RECURSIVE t(n) AS (SELECT 1 UNION SELECT n::bigint FROM t) SELECT * FROM t','42804')
        check('WITH RECURSIVE t(n) AS (SELECT 1 UNION SELECT a.n FROM t a,t b) SELECT * FROM t','42P19')
        check('WITH RECURSIVE t(n) AS (SELECT 1 UNION SELECT sum(n) FROM t) SELECT * FROM t','42P19')
        for name, sql, values in [
            ('walk', tree.replace('4 id', '$1::int id').replace('< 2', '< $2'), (b'4', b'2')),
            ('seq', 'WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM t WHERE n<$1) '
             'SELECT n FROM t WHERE n>$2 ORDER BY n', (b'4', b'1')),
        ]:
            record('parse', client.named_parse(sql, name))
            record('describe', client.named_describe(name))
            record('bind', client.named_bind(name, values=values))
            record('execute', client.named_execute())
            client.sync()
        if native:
            for sql, code in [
                ('WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n FROM t) SELECT * FROM t','54000'),
                ('WITH RECURSIVE t(n) AS (SELECT 1 UNION SELECT n+1 FROM t) SELECT * FROM t','54000'),
                ('SELECT 2147483647+1','22003'),
                ('SELECT 32767::smallint+1::smallint','22003'),
                ('SELECT 9223372036854775807+1','22003'),
            ]:
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-recursive-') as temp:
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
        print(len(expected), 'recursive query observations matched PostgreSQL')


if __name__ == '__main__':
    main()
