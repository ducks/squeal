"""Compare partition ordering with PostgreSQL."""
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
            check('CREATE TABLE signals (k int, s text, t text) PARTITION BY RANGE (k oid_ops, s COLLATE "C", t COLLATE "POSIX")')
            check("CREATE TABLE high PARTITION OF signals FOR VALUES FROM (99,'b','a') TO (-10,'c','d')")
            check("CREATE TABLE other PARTITION OF signals DEFAULT")
            check("INSERT INTO signals VALUES (99,'b','a'), (-11,'a','x'), (1,'f','g'), (-1,'f','g')")
        check('CREATE TABLE invalid(k int) PARTITION BY RANGE (k COLLATE "C")', "42804")
        check('CREATE TABLE invalid(k text) PARTITION BY RANGE (k COLLATE "bogus")', "42704")
        check("SELECT pg_get_partkeydef('signals'::regclass)")
        check("SELECT partclass,partcollation FROM pg_partitioned_table WHERE partrelid='signals'::regclass")
        check("SELECT pg_get_partition_constraintdef('high'::regclass)")
        check("SELECT * FROM high ORDER BY k")
        check("SELECT * FROM other ORDER BY k")
        check("INSERT INTO high VALUES (0, 'z','z')", "23514")
        if restart:
            check("DROP TABLE signals")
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
            print(layout, len(actual), 'partition ordering observations matched PostgreSQL')
