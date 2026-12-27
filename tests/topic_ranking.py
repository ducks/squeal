"""Compare relevance products and grouped topic ranking with PostgreSQL."""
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
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for event in events if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for a in ('1.1::real', '-1.1::float8', '1.10'):
            for b in ('1.2::real', '1.2::float8', '1.2', '2', 'NULL'):
                check(f'SELECT {a} * {b}, {b} * {a}')
        for ty, exponent in [('float4', 30), ('float8', 250)]:
            for power in (exponent, -exponent):
                value = f"'1e{power}'::{ty}"
                check(f'SELECT {value} * {value}', '22003')
            check(f"SELECT 'Infinity'::{ty} * '0'::{ty}, 'NaN'::{ty} * '1'::{ty}")
            check(f'CREATE TABLE vals_{ty} (n {ty})')
            for data in ('', '(NULL), (2), (-3)', "('Infinity'), ('-Infinity'), ('NaN')"):
                if data:
                    check(f'INSERT INTO vals_{ty} VALUES {data}')
                check(f'SELECT min(n), max(n) FROM vals_{ty}')
        check('CREATE TABLE topics(id int, priority int, closed bool)')
        check('ALTER TABLE topics ADD CONSTRAINT pk PRIMARY KEY(id)')
        check('CREATE TABLE posts(topic_id int, n int, data tsvector)')
        check('INSERT INTO topics VALUES(1,3,true),(2,4,false),(3,5,true),(4,NULL,false)')
        check("INSERT INTO posts VALUES(1,1,'garden:1A'),(1,2,'garden:3D'),"
              "(2,1,'flowers:1A'),(2,2,'garden:1B,2B'),(3,1,'garden:3C'),(4,1,NULL)")
        rank = """ts_rank_cd(data, 'garden:*ABCD'::tsquery, 0|32) *
            (CASE priority WHEN 3 THEN 0.8 WHEN 4 THEN 1.2 ELSE 1.0 END *
             CASE WHEN closed THEN 0.9 ELSE 1.0 END)"""
        grouped = f"""SELECT topics.id, min(posts.n) AS n FROM posts
            JOIN topics ON topics.id = posts.topic_id WHERE data @@ 'garden:*'::tsquery
            GROUP BY topics.id ORDER BY max(CASE priority WHEN 5 THEN 3 ELSE 2 END) DESC,
            max({rank}) DESC, topics.closed LIMIT 6 OFFSET 0"""
        check(grouped)
        check(f"""SELECT posts.topic_id, posts.n, x.row_number FROM posts JOIN
             (SELECT *, row_number() over() row_number FROM ({grouped}) groupset) x
             ON x.id = posts.topic_id AND x.n = posts.n ORDER BY x.row_number""")
        stmt = "SELECT max($1::float4 * $2::numeric) AS score"
        record('parse', client.named_parse(stmt, 'score'))
        record('describe', client.named_describe('score'))
        for weight in (b'0.85', b'1.2', None):
            record('bind', client.named_bind('score', values=(b'0.4', weight)))
            record('execute', client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-topic-ranking-') as temp:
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
        print(len(expected), 'topic ranking observations matched PostgreSQL')


if __name__ == '__main__':
    main()
