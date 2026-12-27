"""Compare the PostgreSQL adapter's primary key query, including extended protocol and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


PRIMARY = """SELECT a.attname
FROM pg_index i
JOIN pg_attribute a
  ON a.attrelid = i.indrelid
  AND a.attnum = ANY(i.indkey)
WHERE i.indrelid = '"articles"'::regclass
  AND i.indisprimary
ORDER BY array_position(i.indkey, a.attnum)"""

INDEXES = """SELECT c.relname, i.indnatts, i.indnkeyatts, i.indisunique,
  i.indnullsnotdistinct, i.indisprimary, i.indisvalid, i.indisready,
  i.indislive, i.indkey
FROM pg_catalog.pg_index i JOIN pg_class c ON c.oid = i.indexrelid
WHERE i.indrelid = 'articles'::regclass ORDER BY c.relname"""


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier']) for event in events
                      if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, fields, rows(events)))

        def check(sql):
            record(sql, query(client, sql))

        sql = PRIMARY
        if not restart:
            check("SELECT 'pg_catalog.pg_index'::regclass::oid")
            check("CREATE TABLE articles (id int, name text, group_id integer, tags integer[], stamp timestamp)")
            check(sql)
            check("ALTER TABLE articles ADD CONSTRAINT article_key PRIMARY KEY (group_id, id)")
            check("CREATE UNIQUE INDEX unique_name ON articles (lower(name), id) NULLS NOT DISTINCT")
            check("CREATE INDEX by_name ON articles (name DESC) INCLUDE (id, group_id)")
            check("CREATE INDEX lower_name ON articles (lower(name))")
            check("CREATE INDEX by_stamp ON articles USING brin (stamp)")
            check("CREATE INDEX tagged ON articles USING gin (tags)")
            check(sql)
            check(INDEXES)
            check("BEGIN")
            check("DROP INDEX by_name")
            check("ALTER TABLE articles DROP CONSTRAINT article_key")
            check(sql)
            check(INDEXES)
            check("ROLLBACK")
        check(sql)
        check(INDEXES)
        record('parse', client.named_parse(sql, 'describe_keys'))
        record('describe', client.named_describe('describe_keys'))
        record('bind', client.named_bind('describe_keys'))
        record('execute', client.named_execute())
        client.sync()
        if restart:
            check("DROP TABLE articles")
            check("CREATE TABLE articles (replacement integer)")
            check(sql)
            check(INDEXES)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-index-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
        print(len(expected), 'index observations matched per WAL layout')


if __name__ == '__main__':
    main()
