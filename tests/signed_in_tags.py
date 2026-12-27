"""Compare signed-in topic tracking and JSON aggregates with PostgreSQL."""
import argparse
from contextlib import closing
from pathlib import Path
import shutil
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            columns = [(c['name'], c['oid'], c['length'], c['modifier'], c.get('format'))
                       for event in events if event['tag'] == 'T' for c in event['columns']]
            results.append((sql, columns, [e['value_hex'] for e in events if e['tag'] == 'D'],
                            [e['command'] for e in events if e['tag'] == 'C'], code))

        def check(sql, code=None):
            events = query(client, sql)
            record(sql, events, code)

        check("CREATE TABLE topics (id bigint, fresh bool)")
        check("CREATE TABLE topic_tags (topic_id int, tag_id int)")
        check("CREATE TABLE tags (id int, label varchar)")
        check("INSERT INTO topics VALUES (1,true),(2,false),(3,true),(NULL,true)")
        check("INSERT INTO topic_tags VALUES (1,8),(2,5),(1,8),(2,9),(NULL,5)")
        check("""INSERT INTO tags VALUES (5,'wild "mint"'),(8,'園'),(9,NULL)""")
        check("SELECT JSON_BUILD_OBJECT(), JSON_BUILD_OBJECT('a',true,'b',NULL,'c','hi')")
        check("SELECT JSON_BUILD_OBJECT('a',1,'a',2,'b','[true]'::json)")
        check("SELECT JSON_BUILD_OBJECT('a')", '22023')
        check("SELECT JSON_BUILD_OBJECT(NULL,1)", '22004')
        check("SELECT JSON_AGG(label), JSON_AGG(id), JSON_AGG(JSON_BUILD_OBJECT('name', label)) FROM tags")
        check("SELECT JSON_AGG(id) FROM tags WHERE id=0")
        check("SELECT tag_id, JSON_AGG(topic_id) FROM topic_tags GROUP BY tag_id ORDER BY 1")
        check("WITH visible AS (SELECT id FROM topics WHERE fresh) SELECT x.id FROM visible x ORDER BY x.id")

        report = """WITH visible AS (
          SELECT DISTINCT id AS topic_id FROM topics WHERE fresh
          UNION ALL SELECT id FROM topics WHERE NOT fresh
        )
        SELECT *, (
          SELECT JSON_AGG(JSON_BUILD_OBJECT('id', tags.id, 'label', tags.label))
          FROM topic_tags JOIN tags ON tags.id=topic_tags.tag_id
          WHERE topic_id = visible.topic_id
        ) tags FROM visible ORDER BY topic_id LIMIT 5000"""
        check(report)
        check(report.replace("topic_id = visible.topic_id", "visible.topic_id = topic_tags.topic_id"))
        check("SELECT id, (SELECT json_agg(m.tag_id) FROM topic_tags m WHERE m.topic_id=t.id) FROM topics t ORDER BY id")
        check("SELECT (SELECT json_agg(id) FROM tags WHERE id=8) AS matched")
        sql = report.replace("ORDER BY topic_id LIMIT 5000", "WHERE visible.topic_id=$1")
        for formats in [(), (1,)]:
            record(sql, client.parse(sql))
            record('describe', client.describe('S'))
            for key in [b'1', b'2', b'3']:
                record('bind', client.bind((key,), results=formats))
                record('describe', client.describe('P'))
                record('execute', client.execute())
                record('sync', client.sync())
        check("INSERT INTO topic_tags VALUES (3,5)")
        check(report)
        if native:
            for suffix in ["LIMIT 1", "ORDER BY tag_id", "GROUP BY tag_id"]:
                bad = report.replace("visible.topic_id\n", f"visible.topic_id {suffix}\n")
                assert error_code(query(client, bad)) == '0A000', bad
            duplicate = "WITH x AS (SELECT id FROM topics) SELECT *, (SELECT id FROM x) FROM x"
            assert error_code(query(client, duplicate)) == '0A000'
            def check_limit(sql, code=None):
                events = query(client, sql)
                assert error_code(events) == code, events

            check_limit("CREATE TABLE large_labels (label text)")
            check_limit("INSERT INTO large_labels VALUES ('" + "x" * 8192 + "')")
            for _ in range(7):
                check_limit("INSERT INTO large_labels SELECT label FROM large_labels")
            check_limit("SELECT json_agg(label) FROM large_labels", '54000')
    return results


def replay(base, store, sql):
    shutil.copytree(store, base / 'restore')
    server = Server(base / 'restore', base)
    try:
        def execute(statement):
            result = server.query(statement)
            assert result.returncode == 0, result.stderr
            return result.stdout.strip()

        assert not execute(sql)
        execute("INSERT INTO tags (id,name,slug,created_at,updated_at) VALUES (1,'garden','garden',now(),now())")
        execute("INSERT INTO topic_tags (id,topic_id,tag_id,created_at,updated_at) VALUES (1,10,1,now(),now())")
        execute("UPDATE topic_users SET last_read_post_number=1, notification_level=3 WHERE user_id=2 AND topic_id=10")
        execute("UPDATE topics SET updated_at=now() WHERE id=10")
        row = execute(sql).split('|')
        assert row[:2] == ['10', '2'] and row[-1] == '[{"id" : 1}]', row
        print('Captured tracking report returned the garden tag on restored topic 10')
    finally:
        server.kill()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--replay', nargs=2, type=Path, metavar=('STORE', 'QUERY'))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='squeal-signed-tags-') as temp:
        base = Path(temp)
        if args.replay:
            store, script = args.replay
            replay(base, store, script.read_text())
            return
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
        print(len(expected), 'signed-in tag observations matched PostgreSQL')


if __name__ == '__main__':
    main()
