"""Compare partition overlap with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE TABLE tags(i varchar) PARTITION BY LIST(i)")
            check("CREATE TABLE a PARTITION OF tags FOR VALUES IN ('a')")
            check("CREATE TABLE z PARTITION OF tags FOR VALUES IN (NULL,'z')")
            check("CREATE TABLE rest PARTITION OF tags DEFAULT")
            check("INSERT INTO tags VALUES('a'),(NULL),('foo')")
            check("CREATE TABLE r(i int) PARTITION BY RANGE(i)")
            check("CREATE TABLE back PARTITION OF r FOR VALUES FROM (10) TO (15)")
            check("CREATE TABLE front PARTITION OF r FOR VALUES FROM (1) TO (8)")
        for lo, hi in ((1,1),(2,1),(-1,7),(1,5),(7,12),(9,11),(0,15)):
            check(f"CREATE TABLE conflict PARTITION OF r FOR VALUES FROM ({lo}) TO ({hi})","42P17")
        for values in ("NULL", "'z'", "'other','a'"):
            check(f"CREATE TABLE conflict PARTITION OF tags FOR VALUES IN ({values})","42P17")
        check("CREATE TABLE conflict PARTITION OF tags FOR VALUES IN ('foo')","23514")
        check("SELECT * FROM z")
        check("SELECT * FROM a")
        check("SELECT pg_get_partition_constraintdef('a'::regclass)")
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
            print(layout, len(actual), 'partition overlap observations matched PostgreSQL')
