"""Compare the complete anonymous tag-count query on populated permission tables."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


VISIBLE = """SELECT tags.id as tag_id, tags.name as tag_name, tags.slug as tag_slug, SUM(stats.topic_count) AS sum_topic_count
  FROM category_tag_stats stats
  JOIN tags ON stats.tag_id = tags.id AND stats.topic_count > 0
 WHERE stats.category_id in (1,2,6,4,5)
  AND tags.target_tag_id IS NULL AND tags.id IN (
    SELECT "tags"."id" FROM "tags"
    WHERE ("tags"."id" NOT IN (
      SELECT "tag_group_memberships"."tag_id" FROM "tag_group_memberships"
      INNER JOIN "tag_groups" ON "tag_groups"."id" = "tag_group_memberships"."tag_group_id"
      INNER JOIN "tag_group_permissions" ON "tag_group_permissions"."tag_group_id" = "tag_groups"."id"
    ) OR "tags"."id" IN (
      SELECT "tag_group_memberships"."tag_id" FROM "tag_group_permissions"
      INNER JOIN "tag_groups" ON "tag_groups"."id" = "tag_group_permissions"."tag_group_id"
      INNER JOIN "tag_group_memberships" ON "tag_group_memberships"."tag_group_id" = "tag_groups"."id"
      WHERE "tag_group_permissions"."group_id" IN (SELECT "groups"."id" FROM (SELECT 0 AS id) AS groups)
    )) AND (tags.id NOT IN (
      SELECT tag_id FROM category_tags
      UNION
      SELECT tgm.tag_id
      FROM tag_group_memberships tgm
      INNER JOIN category_tag_groups ctg ON ctg.tag_group_id = tgm.tag_group_id
    ) OR tags.id IN (
      SELECT tag_id FROM category_tags WHERE category_id IN (1, 2, 6, 4, 5)
      UNION
      SELECT tgm.tag_id
      FROM tag_group_memberships tgm
      INNER JOIN category_tag_groups ctg
        ON ctg.tag_group_id = tgm.tag_group_id AND ctg.category_id IN (1, 2, 6, 4, 5)
    ))
  )
GROUP BY tags.id
ORDER BY sum_topic_count DESC, tag_name ASC
LIMIT 31"""

SCHEMA = [
    "CREATE TABLE tags (id integer, name varchar, slug varchar, target_tag_id integer)",
    "ALTER TABLE tags ADD PRIMARY KEY (id)",
    "CREATE TABLE category_tag_stats (category_id bigint, tag_id bigint, topic_count integer)",
    "CREATE TABLE category_tags (tag_id integer, category_id integer)",
    "CREATE TABLE tag_group_memberships (tag_id integer, tag_group_id integer)",
    "CREATE TABLE category_tag_groups (tag_group_id integer, category_id integer)",
    "CREATE TABLE tag_groups (id integer)",
    "CREATE TABLE tag_group_permissions (tag_group_id integer, group_id integer)",
]

DATA = [
    "INSERT INTO tags VALUES (1,'open','a',NULL),(2,'direct','b',NULL),(3,'hidden','c',NULL),"
    "(4,'public','d',NULL),(5,'staff','e',NULL),(6,'other','f',NULL),(7,'shared','g',NULL),"
    "(8,'alias','h',1),(9,'quiet','i',NULL),(10,'unrestricted','j',NULL)",
    "INSERT INTO category_tag_stats VALUES (1,1,5),(2,1,4),(9,1,100),(4,1,-1),"
    "(1,2,9),(1,3,12),(2,4,7),(2,5,16),(2,6,10),(5,7,8),(1,8,100),(1,9,0),(6,10,2)",
    "INSERT INTO category_tags VALUES (2,9),(2,4),(3,9),(5,1),(7,5)",
    "INSERT INTO tag_groups VALUES (100),(200),(300),(400)",
    "INSERT INTO tag_group_memberships VALUES (4,100),(5,200),(6,300),(7,100),(7,200),(10,400)",
    "INSERT INTO tag_group_permissions VALUES (100,0),(200,42),(300,0)",
    "INSERT INTO category_tag_groups VALUES (100,2),(100,5),(200,9),(300,9)",
]

PUBLIC = [['2', 'direct', 'b', '9'], ['1', 'open', 'a', '9'], ['7', 'shared', 'g', '8'],
          ['4', 'public', 'd', '7'], ['10', 'unrestricted', 'j', '2']]
GRANTED = [['5', 'staff', 'e', '16']] + PUBLIC


def observe(port, setup):
    results = []
    with closing(NamedClient(port)) as client:
        def record(label, events, expected=None):
            assert error_code(events) is None, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            values = rows(events)
            if expected is not None:
                assert values == expected, (label, values, expected)
            results.append((label, fields, values, [e['command'] for e in events if e['tag'] == 'C']))

        def check(sql, expected=None):
            record(sql, query(client, sql), expected)

        def execute(expected):
            record('bind', client.named_bind('visible_tags'))
            record('execute', client.named_execute(), expected)
            record('sync', client.sync())

        if setup:
            for sql in SCHEMA:
                check(sql)
            check(VISIBLE, [])
            for sql in DATA:
                check(sql)
        expected = PUBLIC if setup else GRANTED
        check(VISIBLE, expected)
        record('parse', client.named_parse(VISIBLE, 'visible_tags'))
        record('describe', client.named_describe('visible_tags'))
        execute(expected)
        if setup:
            # Rebind the same prepared statement after changing only a nested relation.
            check("BEGIN")
            check("INSERT INTO category_tags VALUES (3,1)")
            execute([['3', 'hidden', 'c', '12']] + PUBLIC)
            check("ROLLBACK")
            execute(PUBLIC)
            check("INSERT INTO tag_group_permissions VALUES (200,0)")
            execute(GRANTED)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-tag-visibility-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port, True) + observe(pg.port, False)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            actual = []
            for setup in [True, False]:
                server = Server(base / layout, base, layout=layout)
                try:
                    actual.extend(observe(server.port, setup))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (layout, left, right)
        print(len(expected), 'tag visibility observations matched per WAL layout')


if __name__ == '__main__':
    main()
