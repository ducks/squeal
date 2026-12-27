"""Compare live PostgreSQL adapter index discovery, including extended protocol and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


INDEXES = """SELECT DISTINCT i.relname, d.indisunique, d.indkey,
  pg_get_indexdef(d.indexrelid), pg_catalog.obj_description(i.oid, 'pg_class') AS comment,
  d.indisvalid, ARRAY(SELECT pg_get_indexdef(d.indexrelid, k + 1, true)
    FROM generate_subscripts(d.indkey, 1) AS k ORDER BY k) AS columns
FROM pg_class t INNER JOIN pg_index d ON t.oid = d.indrelid
INNER JOIN pg_class i ON d.indexrelid = i.oid
LEFT JOIN pg_namespace n ON n.oid = t.relnamespace
WHERE i.relkind IN ('i', 'I') AND d.indisprimary = 'f' AND t.relname = 'articles'
AND n.nspname = ANY (current_schemas(false)) ORDER BY i.relname"""


DEFINITIONS = """SELECT pg_get_indexdef(indexrelid), pg_get_indexdef(indexrelid, 9, true)
FROM pg_index WHERE indrelid='articles'::regclass ORDER BY 1"""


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

        if not restart:
            check("SELECT 'pg_catalog.pg_index'::regclass::oid")
            check('CREATE TABLE articles (id int, name varchar, "primary" boolean, group_id integer, tags integer[], stamp timestamp)')
            check(INDEXES)
            check("ALTER TABLE articles ADD CONSTRAINT article_key PRIMARY KEY (group_id, id)")
            check("CREATE UNIQUE INDEX unique_name ON articles (lower(name), id) NULLS NOT DISTINCT")
            check("CREATE INDEX by_name ON articles (name DESC) INCLUDE (id, group_id)")
            check("CREATE INDEX lower_name ON articles (lower(name))")
            check('CREATE UNIQUE INDEX flagged ON articles (group_id, "primary") WHERE "primary"')
            check("SELECT ARRAY(SELECT k + 1 FROM generate_subscripts('[4:6]={4,5,6}'::int[], 1) AS k ORDER BY k DESC)")
            check("SELECT pg_get_indexdef(0), pg_get_indexdef(NULL), obj_description(0, 'pg_class')")
            check("COMMENT ON TABLE articles IS 'live description'")
            check("SELECT obj_description('articles'::regclass,'pg_class')")
            check("SELECT pg_get_indexdef('by_name'::regclass,1,false)")
            check("SELECT ARRAY(SELECT k FROM generate_subscripts(NULL::int[],1) AS k)")
            check("CREATE UNIQUE INDEX dated ON articles (((stamp)::date))")
            check("CREATE UNIQUE INDEX fallback ON articles (coalesce(group_id,-1),id)")
            check('CREATE INDEX prefix ON articles ("left"(name, 10))')
            check('CREATE INDEX unread ON articles (("primary" AND NOT "primary"), ((NOT "primary") AND (id <> ALL (ARRAY[5,9]))))')
            check("CREATE INDEX field ON articles (((name)::jsonb ->> 'title'::text))")
            check("CREATE INDEX by_stamp ON articles USING brin (stamp)")
            check("CREATE INDEX tagged ON articles USING gin (tags)")
            check(INDEXES)
            check(DEFINITIONS)
            check("BEGIN")
            check("DROP INDEX by_name")
            check("ALTER TABLE articles DROP CONSTRAINT article_key")
            check(INDEXES)
            check(DEFINITIONS)
            check("ROLLBACK")
        check(INDEXES)
        check(DEFINITIONS)
        record('parse', client.named_parse(INDEXES, 'read_indexes'))
        record('describe', client.named_describe('read_indexes'))
        record('bind', client.named_bind('read_indexes'))
        record('execute', client.named_execute())
        client.sync()
        if restart:
            check("DROP TABLE articles")
            check("CREATE TABLE articles (replacement integer)")
            check(INDEXES)
            check(DEFINITIONS)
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
        print(len(expected), 'live index discovery observations matched per WAL layout')


if __name__ == '__main__':
    main()
