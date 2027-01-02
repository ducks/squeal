"""Compare partition UNIQUE attachment with PostgreSQL."""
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

        if not restart:
            check("CREATE TABLE items(a int UNIQUE,b char) PARTITION BY LIST(a)")
            check("CREATE TABLE reordered(b char,a int UNIQUE)")
            check("ALTER TABLE items ATTACH PARTITION reordered FOR VALUES IN (1,2)")
            check("CREATE TABLE plain(a int,b char)")
            check("ALTER TABLE items ATTACH PARTITION plain FOR VALUES IN (3)")
            check("INSERT INTO items VALUES(1,'a'),(3,'c') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("INSERT INTO items VALUES(1,'b'),(3,'d') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("CREATE TABLE letters(a int,b text,c int) PARTITION BY RANGE(a)")
            check("CREATE UNIQUE INDEX ON letters(a,b)")
            check("CREATE TABLE leaf(old text,c int,a int,b text)")
            check("ALTER TABLE leaf DROP old")
            check("ALTER TABLE letters ATTACH PARTITION leaf FOR VALUES FROM(0) TO(10)")
            check("INSERT INTO letters VALUES(1,'one',1)")
            check("INSERT INTO letters VALUES(1,'one',2) ON CONFLICT(a,b) DO UPDATE SET c=excluded.c RETURNING *")
            check("INSERT INTO letters VALUES(1,'one',3)", "23505")
        check("SELECT pg_partition_root('reordered_a_key'::regclass)")
        check("SELECT pg_partition_root('plain_a_key'::regclass)")
        check("SELECT * FROM items ORDER BY a")
        check("SELECT * FROM letters")
        if restart:
            check("INSERT INTO items VALUES(1,'x') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("DROP TABLE items,letters")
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
            print(layout, len(actual), 'UNIQUE attachment observations matched PostgreSQL')
