"""Probe grouped topic links against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


LINKS = """SELECT ftl.url,
       COALESCE(ft.title, ftl.title) AS title,
       ftl.link_topic_id,
       ftl.reflection,
       ftl.internal,
       ftl.domain,
       MIN(ftl.user_id) AS user_id,
       SUM(clicks) AS clicks
FROM topic_links AS ftl
JOIN posts AS source_posts ON ftl.post_id = source_posts.id
LEFT JOIN topics AS ft ON ftl.link_topic_id = ft.id
LEFT JOIN categories AS c ON c.id = ft.category_id
LEFT JOIN posts AS target_posts ON ftl.link_post_id = target_posts.id
WHERE (ftl.topic_id = 5) AND (source_posts.deleted_at IS NULL) AND (source_posts.post_type IN (1,2,3)) AND (source_posts.hidden = false) AND (ft.deleted_at IS NULL
AND (ft.id IS NULL OR ft.visible = true)
AND (ftl.internal = false OR ft.id IS NOT NULL)
AND (ftl.link_post_id IS NULL OR (target_posts.id IS NOT NULL AND target_posts.deleted_at IS NULL))
) AND (ftl.extension IS NULL OR ftl.extension NOT IN ('png','jpg','gif')) AND (COALESCE(ft.archetype, 'regular') <> 'private_message') AND (clicks > 0) AND (NOT COALESCE(c.read_restricted, false))
GROUP BY ftl.url, ft.title, ftl.title, ftl.link_topic_id, ftl.reflection, ftl.internal, ftl.domain
ORDER BY clicks DESC, count(*) DESC
LIMIT 51"""


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('CREATE TABLE topic_links(url text,title text,link_topic_id int,reflection boolean,'
              'internal boolean,domain text,user_id int,clicks int,post_id int,topic_id int,'
              'link_post_id int,extension text)')
        check('CREATE TABLE posts(id int,deleted_at timestamp,post_type int,hidden boolean)')
        check('CREATE TABLE categories(id int,read_restricted boolean)')
        check('CREATE TABLE topics(id int,title text,category_id int,deleted_at timestamp,'
              'visible boolean,archetype text)')
        check(LINKS)
        check("INSERT INTO categories VALUES (1,false),(2,true)")
        check("INSERT INTO posts VALUES (1,NULL,1,false),(2,NULL,1,true)")
        check("INSERT INTO topics VALUES (6,'Target',1,NULL,true,'regular'),"
              "(7,'Hidden',2,NULL,true,'regular')")
        check("INSERT INTO topic_links VALUES "
              "('a','A',6,false,true,'site',7,4,1,5,NULL,NULL),"
              "('a','A',6,false,true,'site',3,6,1,5,NULL,NULL),"
              "('b','B',NULL,false,false,'elsewhere',8,10,1,5,NULL,NULL),"
              "('c','C',7,false,true,'site',1,50,1,5,NULL,NULL),"
              "('d','D',6,false,true,'site',1,60,2,5,NULL,NULL)")
        check(LINKS)
        assert results[-1][2] == [
            ['a','Target','6','f','t','site','3','10'],
            ['b','B',None,'f','f','elsewhere','8','10'],
        ]
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-links-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'topic link observations matched PostgreSQL')


if __name__ == '__main__':
    main()
