"""Compare bounded UNION plans and extended queries against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from disabled_timeout import normalized
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            results.append((sql, normalized(events) if code is None else code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE direct_tags (tag_id int, category_id int)")
        check("CREATE TABLE members (tag_id int, group_id int)")
        check("CREATE TABLE visible_groups (group_id int, category_id int)")
        check("INSERT INTO direct_tags VALUES (2,1),(2,2),(3,3),(NULL,1)")
        check("INSERT INTO members VALUES (1,1),(2,1),(NULL,2),(4,3)")
        check("INSERT INTO visible_groups VALUES (1,1),(2,2),(3,3)")
        check("CREATE VIEW all_tags AS SELECT tag_id FROM direct_tags")
        check("(SELECT 1 AS n LIMIT 0) UNION ALL (SELECT 2 LIMIT 1) ORDER BY n")
        check("(SELECT 1 AS n UNION ALL SELECT 3 ORDER BY n DESC LIMIT 1) UNION SELECT 2 ORDER BY n")
        check("SELECT 1 UNION ALL (SELECT tag_id FROM members ORDER BY tag_id DESC LIMIT 2) LIMIT 1")
        check("(SELECT category_id AS id FROM direct_tags ORDER BY category_id LIMIT 1 OFFSET 1) "
              "UNION ALL (SELECT group_id FROM members ORDER BY group_id DESC LIMIT 1) ORDER BY id DESC")
        check("(SELECT '1') UNION (SELECT 2) ORDER BY 1")
        flags = ' UNION '.join(
            f'(SELECT {i} FROM {table} WHERE {field}={i} LIMIT 1)'
            for i in (6, 3, 4, 8, 10, 7, 2)
            for table, field in [('direct_tags','category_id'), ('members','group_id')]
        )
        check(flags + " ORDER BY 1")
        left = "SELECT tag_id FROM direct_tags WHERE category_id IN (1,2)"
        right = ("SELECT m.tag_id FROM members m INNER JOIN visible_groups g "
                 "ON g.group_id=m.group_id AND g.category_id IN (1,2)")
        for operator in ("UNION", "UNION DISTINCT", "UNION ALL"):
            check(f"{left} {operator} {right} ORDER BY tag_id")
            check(f"{left} {operator} {right} ORDER BY 1 DESC LIMIT 2 OFFSET 1")
            check(f"SELECT tag_id FROM members {operator} SELECT * FROM all_tags ORDER BY 1")
            check(f"SELECT NULL AS item {operator} SELECT NULL ORDER BY item")
            check(f"SELECT '1' AS n {operator} SELECT 1::bigint ORDER BY n")
            check(f"SELECT 3::smallint AS n {operator} SELECT 1 ORDER BY n")
            check(f"SELECT 1 AS n, NULL AS t {operator} SELECT NULL, 'abc' ORDER BY n,t")
            check(f"SELECT 'a'::varchar(2) AS name {operator} SELECT 'a'::varchar(4) ORDER BY 1")
        check("SELECT 1 AS n UNION SELECT 1 UNION ALL SELECT 1 ORDER BY n")
        check("SELECT 1 AS n UNION ALL SELECT 1 UNION SELECT 1 ORDER BY n")
        check("SELECT NULL UNION SELECT NULL UNION SELECT 1", "42804")
        check("SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 OFFSET 1 LIMIT 1")
        check("SELECT 1 UNION SELECT 1,2", "42601")
        check("SELECT 1 UNION SELECT true", "42804")
        check("SELECT 1 AS a UNION SELECT 2 AS b ORDER BY b", "42703")
        check("SELECT 1 UNION SELECT 2 ORDER BY 2", "42P10")
        check("SELECT 1 AS n,1 AS n UNION ALL SELECT 2,3 ORDER BY n", "42702")
        check("SELECT 1 AS n UNION ALL SELECT 2 ORDER BY n + 1", "0A000")
        check("SELECT 1 UNION SELECT 2 LIMIT -1", "2201W")
        check("SELECT 1 UNION SELECT 2 OFFSET -1", "2201X")
        check("SELECT 1 UNION SELECT missing FROM members", "42703")
        check("SELECT 1 UNION SELECT tag_id FROM missing", "42P01")
        check("SELECT 'direct_tags'::regclass UNION ALL SELECT 'members'::regclass")
        check("SELECT 1 UNION SELECT 2 LIMIT 0")
        check("SELECT DISTINCT tag_id FROM direct_tags UNION ALL SELECT tag_id FROM members ORDER BY 1")
        for name, sql, values in [
            ('local_limit', '(SELECT tag_id AS id FROM direct_tags ORDER BY 1 LIMIT $1) '
             'UNION ALL (SELECT tag_id FROM members ORDER BY 1 LIMIT $2) ORDER BY id', (b'2',b'1')),
            ('find', "SELECT tag_id FROM direct_tags WHERE category_id=$1 UNION ALL "
                     "SELECT tag_id FROM members WHERE group_id=$2 ORDER BY 1 LIMIT $3",
             (b'1', b'1', b'3')),
            ('infer', "SELECT $1 AS n UNION SELECT 2 ORDER BY n", (b'7',)),
            ('infer2', "SELECT 2 AS n UNION SELECT $1 ORDER BY n", (b'7',)),
            ('views', "SELECT tag_id FROM members UNION SELECT tag_id FROM all_tags ORDER BY 1", ()),
        ]:
            record(sql, client.named_parse(sql, name))
            record(sql, client.named_describe(name))
            record(sql, client.named_bind(name, values=values))
            record(sql, client.named_execute())
            record(sql, client.sync())
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-union-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'UNION comparisons matched PostgreSQL')


if __name__ == '__main__':
    main()
