"""Compare attachment and reordered partition trees with PostgreSQL."""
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

        scan = "SELECT tableoid::regclass,* FROM parcels ORDER BY a,b"
        attach = "ALTER TABLE parcels ATTACH PARTITION branch FOR VALUES FROM (1,1) TO (1,10)"
        if not restart:
            check("CREATE TABLE parcels (a int,b int) PARTITION BY RANGE(a,b)")
            check("CREATE TABLE branch (b int NOT NULL,a int NOT NULL) PARTITION BY RANGE ((b+0))")
            check("CREATE TABLE tip (a int NOT NULL,b int NOT NULL)")
            check("INSERT INTO tip VALUES (2,4)")
            check("ALTER TABLE branch ATTACH PARTITION tip FOR VALUES FROM (1) TO (6)")
            check(attach, "23514")
            check("SELECT * FROM branch")
            check(scan)
            check("TRUNCATE branch")
            check("INSERT INTO branch VALUES (4,1)")
            check("BEGIN")
            check(attach)
            check(scan)
            check("ROLLBACK")
            check(scan)
            check(attach)
            check("INSERT INTO parcels VALUES (1,5)")
            check("INSERT INTO parcels VALUES (1,2),(1,9)", "23514")
            check("INSERT INTO branch VALUES (5,2)", "23514")
            check("INSERT INTO tip VALUES (2,5)", "23514")
            check("INSERT INTO tip VALUES (1,6)", "23514")
            check("INSERT INTO branch VALUES (2,1)")
            check("CREATE TABLE tail PARTITION OF branch FOR VALUES FROM (6) TO (10)")
            check("INSERT INTO parcels VALUES (1,9)")
            check("CREATE TABLE reverse_bin (b int, a int)")
            check("ALTER TABLE parcels ATTACH PARTITION reverse_bin FOR VALUES FROM (1,10) TO (1,20)")
            check("INSERT INTO parcels VALUES (1,11)")
            check("INSERT INTO reverse_bin VALUES (10,1)")
            check("INSERT INTO reverse_bin VALUES (19,2)", "23514")
            check("CREATE TABLE spill PARTITION OF parcels DEFAULT PARTITION BY RANGE(a)")
            check("CREATE TABLE overflow PARTITION OF spill FOR VALUES FROM (2) TO (5)")
            check("INSERT INTO parcels VALUES (2,1)")
            check("CREATE TABLE conflict PARTITION OF parcels FOR VALUES FROM (2,0) TO (2,5)", "23514")
            check("CREATE TABLE events (a int, b text, c int) PARTITION BY RANGE (a)")
            check("CREATE TABLE section (c int, a int, b text) PARTITION BY LIST (b)")
            check("CREATE TABLE raw (b text, c int NOT NULL, a int)")
            check("ALTER TABLE section ATTACH PARTITION raw FOR VALUES IN ('a','b')")
            check("ALTER TABLE events ATTACH PARTITION section FOR VALUES FROM (1) TO (10)")
            check("INSERT INTO events VALUES (2,'a',100),(4,'b',101)")
            check("INSERT INTO raw VALUES ('a',1,20)", "23514")
            check("INSERT INTO events VALUES (2,'a',NULL)", "23502")
            check("INSERT INTO section VALUES (NULL,2,'a')", "23502")
            check("INSERT INTO raw VALUES ('a',NULL,2)", "23502")
        check(scan)
        check("SELECT * FROM tip ORDER BY b")
        check("SELECT * FROM branch ORDER BY b")
        check("SELECT * FROM raw ORDER BY a")
        check("SELECT * FROM events ORDER BY a")
        check("SELECT pg_get_partition_constraintdef('tip'::regclass)")
        check("SELECT pg_partition_root('tip'::regclass)")
        if restart:
            check("INSERT INTO tip VALUES (2,1)", "23514")
            check("INSERT INTO parcels VALUES (1,1),(1,6),(1,14)")
            check(scan)
            check("DROP TABLE parcels,events")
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
            print(layout, len(actual), 'range attachment observations matched PostgreSQL')
