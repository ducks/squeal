"""Compare scalar RANGE expressions with PostgreSQL."""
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
                       if e['tag'] == 'E' and code == '23514']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        scan = "SELECT tableoid::regclass, * FROM bins"
        if not restart:
            check("CREATE TABLE shifted (b int NOT NULL, a int NOT NULL) PARTITION BY RANGE ((b+0))")
            check("SELECT pg_get_partkeydef('shifted'::regclass)")
            check("CREATE TABLE middle PARTITION OF shifted FOR VALUES FROM (2) TO (5)")
            check("INSERT INTO shifted VALUES (2,1),(4,1)")
            check("INSERT INTO shifted VALUES (5,1)", "23514")
            check("SELECT tableoid::regclass, * FROM shifted")
            check("CREATE TABLE bins (note text, n int) PARTITION BY RANGE ((n + -3))")
            check("SELECT pg_get_partkeydef('bins'::regclass)")
            check("INSERT INTO bins VALUES ('missing',4)", "23514")
            check("CREATE TABLE positive PARTITION OF bins FOR VALUES FROM (1) TO (5)")
            check("CREATE TABLE negative PARTITION OF bins FOR VALUES FROM (MINVALUE) TO (0)")
            check("SELECT pg_get_partition_constraintdef('positive'::regclass)")
            check("INSERT INTO bins VALUES ('lo',4),('hi',7),('negative',2)")
            check("INSERT INTO bins VALUES ('valid',5),('gap',3)", "23514")
            check("INSERT INTO bins VALUES ('overflow',-2147483648)", "22003")
            check("INSERT INTO positive VALUES ('invalid',8)", "23514")
            check("INSERT INTO negative VALUES ('null',NULL)", "23514")
            check(scan)
            check("CREATE TABLE spare PARTITION OF bins DEFAULT")
            check("INSERT INTO bins VALUES ('gap',3),('null',NULL),('later',10)")
            check("CREATE TABLE collides PARTITION OF bins FOR VALUES FROM (7) TO (9)", "23514")
            check("CREATE TABLE high PARTITION OF bins FOR VALUES FROM (8) TO (MAXVALUE)")
            check("INSERT INTO bins VALUES ('max',2147483647)")
            check("INSERT INTO spare VALUES ('outside',11)", "23514")
            check("CREATE TABLE further (a int) PARTITION BY RANGE ((a + 2))")
            check("CREATE TABLE all_further PARTITION OF further DEFAULT")
            check("INSERT INTO further VALUES (2147483647)", "22003")
            check("BEGIN")
            check("INSERT INTO bins VALUES ('rollback',6)")
            check("ROLLBACK")
        check(scan)
        check("SELECT pg_get_partition_constraintdef('spare'::regclass)")
        if restart:
            check("INSERT INTO bins VALUES ('again',6),('other',NULL)")
            check("INSERT INTO positive VALUES ('bad',3)", "23514")
            check(scan)
            check("DROP TABLE shifted, bins, further")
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
            print(layout, len(actual), 'scalar range expression observations matched PostgreSQL')
