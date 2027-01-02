"""Compare partition column changes with PostgreSQL."""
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
                       if e['tag'] == 'E' and code in ('23514', '23502', '42P16')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        scan = "SELECT tableoid::regclass,* FROM root ORDER BY a,b"
        def layout():
            for name in ['root','branch','tip']:
                check("SELECT attname,attnum,attisdropped FROM pg_attribute "
                      f"WHERE attrelid='{name}'::regclass AND attnum>0 ORDER BY attnum")
        if not restart:
            check("CREATE TABLE root (a int,b int,c text) PARTITION BY RANGE(a)")
            check("CREATE TABLE branch (b int,c text,a int) PARTITION BY LIST (b)")
            check("CREATE TABLE tip (c text,b int,a int)")
            check("ALTER TABLE branch ATTACH PARTITION tip FOR VALUES IN (2)")
            check("ALTER TABLE root ATTACH PARTITION branch FOR VALUES FROM (1) TO (5)")
            check("INSERT INTO root VALUES (1,2,'one')")
            check("ALTER TABLE root ADD d int, ADD d int", "42701")
            check("ALTER TABLE root ADD d int, ADD e int NOT NULL", "23502")
            check("ALTER TABLE ONLY root DROP c", "42P16")
            check("ALTER TABLE tip DROP c", "42P16")
            check("ALTER TABLE root DROP a", "42P16")
            check("ALTER TABLE root DROP b", "42P16")
            layout()
            check("ALTER TABLE root ADD d int, ADD COLUMN e int")
            check("ALTER TABLE root DROP e")
            check("INSERT INTO root VALUES (2,2,'two',4)")
            check(scan)
            check("ALTER TABLE root DROP d")
            check("ALTER TABLE root ADD e int, ADD d int")
            check("ALTER TABLE root DROP e")
            check("INSERT INTO root VALUES (3,2,'three',6)")
            check("BEGIN")
            check("ALTER TABLE root DROP c")
            check(scan)
            check("ROLLBACK")
            check("COMMENT ON COLUMN root.d IS 'late field'")
        check(scan)
        layout()
        check("SELECT objsubid,description FROM pg_description WHERE objoid='root'::regclass")
        check("SELECT * FROM tip ORDER BY a")
        if restart:
            check("INSERT INTO root VALUES (4,2,'four',8)")
            check("INSERT INTO root VALUES (4,3,'outside',8)", "23514")
            check(scan)
            check("DROP TABLE root")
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
            print(layout, len(actual), 'partition ALTER observations matched PostgreSQL')
