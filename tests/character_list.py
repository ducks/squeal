"""Compare fixed-width character LIST partition keys with PostgreSQL."""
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

        scan = "SELECT tableoid::regclass,* FROM labels ORDER BY a"
        if not restart:
            check("CREATE TABLE letters(a int, b char) PARTITION BY LIST(b)")
            check("CREATE TABLE single_letter PARTITION OF letters FOR VALUES IN ('a')")
            check("INSERT INTO letters VALUES (1)", "23514")
            check("INSERT INTO letters VALUES (2,'a')")
            check("SELECT * FROM letters")
            check("CREATE TABLE labels(a int, b char(3)) PARTITION BY LIST(b)")
            check("CREATE TABLE short PARTITION OF labels FOR VALUES IN ('a','bc  ')")
            check("CREATE TABLE duplicate PARTITION OF labels FOR VALUES IN ('a ')", "42P17")
            check("CREATE TABLE long_label PARTITION OF labels FOR VALUES IN ('four')", "22001")
            check("INSERT INTO labels VALUES (1,'a'),(2,'bc '),(3,'a  ')")
            check("INSERT INTO labels VALUES (4,'b')","23514")
            check("INSERT INTO labels VALUES (5)","23514")
            check("INSERT INTO short VALUES (6,'b')","23514")
            check("CREATE TABLE blank(b char(3),a int)")
            check("ALTER TABLE labels ATTACH PARTITION blank FOR VALUES IN ('','é')")
            check("INSERT INTO labels VALUES (7,'  '),(8,'é')")
            check("CREATE TABLE rest PARTITION OF labels DEFAULT")
            check("INSERT INTO labels VALUES (9,'x'),(10,NULL)")
            check("CREATE TABLE newlabel PARTITION OF labels FOR VALUES IN ('x ')", "23514")
            check("INSERT INTO rest VALUES (11,'é ')", "23514")
        check(scan)
        check("SELECT pg_get_partition_constraintdef('short'::regclass)")
        check("SELECT pg_get_partition_constraintdef('rest'::regclass)")
        if restart:
            check("INSERT INTO labels VALUES (12,'a'),(13,'é  '),(14,NULL)")
            check(scan)
            check("DROP TABLE letters,labels")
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
            print(layout, len(actual), 'character LIST observations matched PostgreSQL')
