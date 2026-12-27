"""Compare the PostgreSQL adapter's column query, including extended protocol and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


COLUMNS = """SELECT a.attname, format_type(a.atttypid, a.atttypmod),
       pg_get_expr(d.adbin, d.adrelid), a.attnotnull, a.atttypid, a.atttypmod,
       c.collname, col_description(a.attrelid, a.attnum) AS comment,
       attidentity AS identity,
       attgenerated as attgenerated
  FROM pg_attribute a
  LEFT JOIN pg_attrdef d ON a.attrelid = d.adrelid AND a.attnum = d.adnum
  LEFT JOIN pg_type t ON a.atttypid = t.oid
  LEFT JOIN pg_collation c ON a.attcollation = c.oid AND a.attcollation <> t.typcollation
 WHERE a.attrelid = '{}'::regclass
   AND a.attnum > 0 AND NOT a.attisdropped
 ORDER BY a.attnum"""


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

        sql = COLUMNS.format('"articles"')
        if not restart:
            check("SELECT 'pg_catalog.pg_attribute'::regclass::oid, 'pg_attrdef'::regclass::oid")
            check("CREATE SEQUENCE article_seq")
            check("CREATE TABLE articles (id bigint DEFAULT nextval('article_seq'::regclass), "
                  "name varchar(48) NOT NULL, visible boolean DEFAULT false, score integer DEFAULT 0, "
                  "label text DEFAULT 'a''b'::text, stamp timestamp(3), tags text[], note text DEFAULT NULL)")
            check(sql)
            check("ALTER TABLE articles ADD CONSTRAINT article_key PRIMARY KEY (id)")
            check("COMMENT ON COLUMN articles.name IS 'display name'")
            check("CREATE VIEW article_view AS SELECT id, name FROM articles")
            check("BEGIN")
            check("ALTER TABLE articles ALTER COLUMN score SET DEFAULT 3")
            check("COMMENT ON COLUMN articles.name IS 'temporary'")
            check(sql)
            check("ROLLBACK")
        check(sql)
        check(COLUMNS.format('public.article_view'))
        check("SELECT attnum,attname,attlen,attndims,atthasdef,attcollation FROM pg_catalog.pg_attribute "
              "WHERE attrelid = 'public.articles'::regclass AND attnum > 0 ORDER BY attnum")
        check("SELECT adnum,pg_get_expr(adbin,adrelid) FROM pg_catalog.pg_attrdef "
              "WHERE adrelid='articles'::regclass ORDER BY adnum")
        record('parse', client.named_parse(sql, 'describe_columns'))
        record('describe', client.named_describe('describe_columns'))
        record('bind', client.named_bind('describe_columns'))
        record('execute', client.named_execute())
        client.sync()
        if restart:
            check("ALTER TABLE articles ALTER COLUMN visible DROP DEFAULT")
            check(sql)
            check("DROP VIEW article_view")
            check("DROP TABLE articles")
            check("CREATE TABLE articles (replaced integer)")
            check(sql)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-columns-') as temp:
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
        print(len(expected), 'column observations matched per WAL layout')


if __name__ == '__main__':
    main()
