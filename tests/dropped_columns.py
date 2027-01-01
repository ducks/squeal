"""Compare dropped columns and physical attribute numbers with PostgreSQL."""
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

        def attributes(name):
            check("SELECT attname,attnum,atttypid,attlen,attbyval,attalign,attstorage,"
                  "attnotnull,attisdropped,attcollation,attstattarget,attinhcount,attislocal,atttypmod "
                  f"FROM pg_attribute WHERE attrelid='{name}'::regclass AND attnum>0 ORDER BY attnum")
            check(f"SELECT relnatts FROM pg_class WHERE oid='{name}'::regclass")
            check(f"SELECT conname,conkey FROM pg_constraint WHERE conrelid='{name}'::regclass ORDER BY conname")

        if not restart:
            check("CREATE TABLE items (a int, b int NOT NULL, c text, d int NOT NULL UNIQUE)")
            check("INSERT INTO items VALUES (1,2,'three',4)")
            check("ALTER TABLE items DROP c")
            check("BEGIN")
            check("ALTER TABLE items DROP COLUMN b")
            attributes("items")
            check("ROLLBACK")
            attributes("items")
            check("ALTER TABLE items DROP b")
            check("ALTER TABLE items ADD b int NOT NULL", "23502")
            check("ALTER TABLE items ADD b int")
            check("INSERT INTO items VALUES (1,NULL,2)", "23502")
            check("INSERT INTO items VALUES (2,4,3)", "23505")
            check("INSERT INTO items VALUES (2,5,3)")
            check("CREATE TABLE root (a int,b int) PARTITION BY RANGE(a,b)")
            check("CREATE TABLE branch (b int NOT NULL,a int NOT NULL) PARTITION BY RANGE ((b+0))")
            check("CREATE TABLE tip (LIKE branch)")
            check("ALTER TABLE tip DROP a")
            check("ALTER TABLE tip ADD a int")
            check("ALTER TABLE tip DROP a")
            check("ALTER TABLE tip ADD a int NOT NULL")
            attributes("tip")
            check("ALTER TABLE branch ATTACH PARTITION tip FOR VALUES FROM (1) TO (6)")
            check("ALTER TABLE root ATTACH PARTITION branch FOR VALUES FROM (1,1) TO (1,10)")
            check("INSERT INTO root VALUES (1,5)")
            check("ALTER TABLE root ADD c text")
            check("INSERT INTO root VALUES (1,2,'two')")
        attributes("items")
        attributes("tip")
        check("SELECT * FROM items ORDER BY a")
        check("SELECT indkey FROM pg_index WHERE indrelid='items'::regclass")
        check("SELECT tableoid::regclass,* FROM root ORDER BY a,b")
        check("SELECT * FROM tip ORDER BY b")
        if restart:
            check("INSERT INTO root VALUES (1,3,'three')")
            check("INSERT INTO tip VALUES (2,2,'outside')","23514")
            check("SELECT * FROM tip ORDER BY b")
            check("DROP TABLE root,items")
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
            print(layout, len(actual), 'dropped column observations matched PostgreSQL')
