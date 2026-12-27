"""Check correlated ARRAY projections against the pinned PostgreSQL reference."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def record(sql, events):
            assert error_code(events) is None, (sql, events)
            results.append((sql, normalized(events)))

        def check(sql):
            record(sql, query(client, sql))

        check("CREATE TABLE topics (id bigint)")
        check("CREATE TABLE members (topic_id int, group_id int, label text)")
        check("INSERT INTO topics VALUES (1),(2),(3),(NULL)")
        check("INSERT INTO members VALUES (2,NULL,'a'),(1,9,'b'),(1,3,NULL),(1,9,'c'),(NULL,2,'d')")
        groups = "ARRAY(SELECT group_id FROM members WHERE members.topic_id = topics.id)"
        check(f"SELECT {groups} FROM topics ORDER BY topics.id")
        check(f"SELECT {groups} AS ids, ARRAY(SELECT m.label FROM members m WHERE topics.id=m.topic_id) AS labels "
              "FROM topics ORDER BY topics.id")
        arm = (f"SELECT DISTINCT topics.id+0 AS topic_id, {groups} AS ids FROM topics "
               "LEFT JOIN members m ON m.topic_id=topics.id WHERE topics.id=1")
        check(arm)
        check(arm + ' UNION ALL ' + arm.replace('id=1', 'id=2'))
        check(f"SELECT {groups} FROM topics WHERE topics.id IN (SELECT topic_id FROM members) ORDER BY topics.id")
        sql = f"SELECT {groups} AS ids FROM topics WHERE topics.id=$1"
        for formats in [(), (1,)]:
            record(sql, client.parse(sql))
            record('describe', client.describe('S'))
            for key in [b'1', b'2', b'3']:
                record('bind', client.bind((key,), results=formats))
                record('describe', client.describe('P'))
                record('execute', client.execute())
                record('sync', client.sync())
        check("INSERT INTO members VALUES (3,1,'added')")
        check(f"SELECT {groups} FROM topics WHERE topics.id=3")
        if native:
            for inner in ["SELECT 1", "SELECT group_id FROM members",
                          "SELECT group_id FROM members WHERE members.topic_id < topics.id",
                          "SELECT group_id FROM members WHERE members.topic_id=topics.id ORDER BY group_id",
                          "SELECT group_id FROM members WHERE members.topic_id=topics.id LIMIT 1"]:
                assert error_code(query(client, f"SELECT ARRAY({inner}) FROM topics")) == '0A000', inner
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-arrays-') as temp:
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
        print(len(expected), 'correlated ARRAY observations matched PostgreSQL')


if __name__ == '__main__':
    main()
