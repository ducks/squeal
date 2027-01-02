"""Compare single-column text ranges with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        scan = "SELECT tableoid::regclass,* FROM labels ORDER BY n"
        if not restart:
            check("CREATE TABLE labels(n int,label text) PARTITION BY RANGE(label)")
            check("CREATE TABLE early PARTITION OF labels FOR VALUES FROM (MINVALUE) TO ('a')")
            check("CREATE TABLE middle(label text,n int) PARTITION BY LIST(label)")
            check("CREATE TABLE alpha PARTITION OF middle FOR VALUES IN ('a')")
            check("CREATE TABLE beta (n int,label text)")
            check("ALTER TABLE middle ATTACH PARTITION beta FOR VALUES IN ('b')")
            check("ALTER TABLE labels ATTACH PARTITION middle FOR VALUES FROM ('a') TO ('c')")
            check("CREATE TABLE late PARTITION OF labels FOR VALUES FROM ('z') TO (MAXVALUE)")
            check("INSERT INTO labels VALUES (1,'a'),(2,'b'),(3,'z'),(4,'A'),(5,'é')")
            check("INSERT INTO labels VALUES (6,'ba')", "23514")
            check("INSERT INTO labels VALUES (7,'c')", "23514")
            check("INSERT INTO labels VALUES (8,NULL)", "23514")
            check("INSERT INTO early VALUES (10,'b')", "23514")
            check("CREATE TABLE occupied PARTITION OF labels FOR VALUES FROM ('b') TO ('d')","42P17")
            check("CREATE TABLE rest PARTITION OF labels DEFAULT")
            check("INSERT INTO labels VALUES (11,NULL),(12,'c')")
            check("CREATE TABLE collision PARTITION OF labels FOR VALUES FROM ('c') TO ('e')","23514")
            check("CREATE TABLE everything(a text) PARTITION BY RANGE(a)")
            check("CREATE TABLE all_values PARTITION OF everything FOR VALUES FROM (MINVALUE) TO (MAXVALUE)")
            check("INSERT INTO everything VALUES ('hello')")
        check(scan)
        check("SELECT * FROM everything")
        check("SELECT pg_get_partition_constraintdef('beta'::regclass)")
        check("SELECT pg_get_partition_constraintdef('rest'::regclass)")
        if restart:
            check("INSERT INTO labels VALUES (13,'Z'),(14,'b'),(15,NULL)")
            check("INSERT INTO beta VALUES (16,'a')","23514")
            check(scan)
            check("DROP TABLE labels,everything")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'text RANGE observations matched PostgreSQL')
