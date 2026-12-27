"""Compare composable pieces of Discourse's tag query on populated tables."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


COUNTS = """SELECT tags.id as tag_id, tags.name as tag_name, tags.slug as tag_slug,
       SUM(stats.topic_count) AS sum_topic_count
  FROM category_tag_stats stats
  JOIN tags ON stats.tag_id = tags.id AND stats.topic_count > 0
 WHERE stats.category_id IN (1,2,6,4,5) AND tags.target_tag_id IS NULL
 GROUP BY tags.id
 ORDER BY sum_topic_count DESC, tag_name ASC
 LIMIT 31"""

ASSIGNMENTS = """SELECT tag_id FROM category_tags WHERE category_id IN (1,2,6,4,5)
  UNION
  SELECT tgm.tag_id
  FROM tag_group_memberships tgm
  INNER JOIN category_tag_groups ctg
    ON ctg.tag_group_id = tgm.tag_group_id AND ctg.category_id IN (1,2,6,4,5)
  ORDER BY tag_id"""

TOTALS = """SELECT tag_id, SUM(topic_count) AS total FROM category_tag_stats
  WHERE category_id = 1 GROUP BY tag_id
  UNION
  SELECT tag_id, SUM(topic_count) FROM category_tag_stats
  WHERE category_id = 2 GROUP BY tag_id
  ORDER BY total DESC, tag_id LIMIT 8"""


def observe(port, setup):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            assert error_code(events) is None, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        def check(sql):
            record(sql, query(client, sql))

        if setup:
            check("CREATE TABLE tags (id integer, name varchar, slug varchar, target_tag_id integer)")
            check("ALTER TABLE tags ADD PRIMARY KEY (id)")
            check("CREATE TABLE category_tag_stats (category_id bigint, tag_id bigint, topic_count integer)")
            check("CREATE TABLE category_tags (tag_id integer, category_id integer)")
            check("CREATE TABLE tag_group_memberships (tag_id integer, tag_group_id integer)")
            check("CREATE TABLE category_tag_groups (tag_group_id integer, category_id integer)")
            check("CREATE VIEW visible_counts AS SELECT tag_id, topic_count "
                  "FROM category_tag_stats WHERE category_id IN (1,2)")
            check(COUNTS)
            check(ASSIGNMENTS)
            check("INSERT INTO category_tags VALUES (1,1),(2,5),(2,4),(4,9)")
            check("INSERT INTO tag_group_memberships VALUES (2,1),(3,1),(5,2)")
            check("INSERT INTO category_tag_groups VALUES (1,1),(1,5),(2,9)")
            check("INSERT INTO tags VALUES (1,'beta','b',NULL),(2,'alpha','a',NULL),(3,'old','o',1)")
            check("INSERT INTO category_tag_stats VALUES (1,1,4),(2,1,4),(2,2,8),(1,3,99),"
                  "(4,2,-3),(7,1,21),(1,2,NULL),(1,404,12)")
            check(COUNTS)
            assert results[-1][2] == [['2','alpha','a','8'], ['1','beta','b','8']]
            check(ASSIGNMENTS)
            assert results[-1][2] == [['1'], ['2'], ['3']]
            check(TOTALS)
            check(TOTALS.replace('UNION', 'UNION ALL'))
            check("INSERT INTO tags VALUES " + ','.join(
                f"({n},'tag{n}','slug{n}',NULL)" for n in range(10, 120)))
            check("INSERT INTO category_tag_stats VALUES " + ','.join(
                f"(1,{n},{n})" for n in range(10, 120)))
        check(COUNTS)
        assert len(results[-1][2]) == 31
        check(ASSIGNMENTS)
        check(TOTALS)
        check("SELECT category_id, SUM(topic_count), SUM(tag_id), SUM(topic_count) "
              "FROM category_tag_stats GROUP BY category_id ORDER BY SUM(topic_count), category_id")
        check("SELECT tag_id, SUM(topic_count) FROM category_tag_stats "
              "WHERE topic_count IS NULL GROUP BY tag_id")
        check("SELECT tag_id, SUM(topic_count) FROM category_tag_stats "
              "WHERE false GROUP BY tag_id")
        check("SELECT DISTINCT SUM(topic_count) AS total FROM category_tag_stats "
              "GROUP BY category_id ORDER BY total")
        check("SELECT SUM(topic_count) FROM category_tag_stats WHERE false UNION ALL "
              "SELECT SUM(topic_count) FROM category_tag_stats ORDER BY 1")
        check("SELECT SUM(topic_count) FROM visible_counts")
        check("SELECT tag_id, SUM(topic_count) FROM visible_counts GROUP BY tag_id "
              "UNION ALL SELECT tag_id, SUM(topic_count) FROM category_tag_stats "
              "WHERE category_id=4 GROUP BY tag_id ORDER BY 1,2")
        for sql in [
            "SELECT tag_id, SUM(topic_count) FROM category_tag_stats GROUP BY 2",
            "SELECT SUM(topic_count) AS total FROM category_tag_stats GROUP BY total",
            "SELECT category_id, SUM(topic_count) FROM category_tag_stats GROUP BY tag_id",
            "SELECT SUM(topic_count) FROM category_tag_stats GROUP BY tag_id ORDER BY category_id",
        ]:
            events = query(client, sql)
            assert error_code(events) == '42803', (sql, events)
            results.append((sql, error_code(events)))
        parameterized = TOTALS.replace('category_id = 1', 'category_id = $1').replace('category_id = 2', 'category_id = $2')
        for i, sql in enumerate([COUNTS, ASSIGNMENTS, TOTALS, parameterized]):
            name = f'tag_query_{i}'
            record('parse', client.named_parse(sql, name))
            record('describe', client.named_describe(name))
            record('bind', client.named_bind(name, values=(b'2', b'1') if sql == parameterized else ()))
            record('execute', client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-tag-counts-') as temp:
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
        print(len(expected), 'tag query observations matched per WAL layout')


if __name__ == '__main__':
    main()
