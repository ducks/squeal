"""Compare multiple DROP COLUMN with PostgreSQL."""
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
            check("CREATE TABLE items(x int,a int PRIMARY KEY,b text,y numeric,c float)")
            check("INSERT INTO items VALUES (9,1,'one',3,4)")
            check("ALTER TABLE items DROP x, DROP missing", "42703")
            check("SELECT * FROM items")
            check("BEGIN")
            check("ALTER TABLE items DROP x,DROP COLUMN y")
            check("ROLLBACK")
            check("SELECT * FROM items")
            check("ALTER TABLE items DROP COLUMN x,DROP COLUMN y")
            check("INSERT INTO items VALUES(1,'two',5) ON CONFLICT(a) DO UPDATE SET b=excluded.b,c=excluded.c RETURNING *")
            check("INSERT INTO items VALUES(1,'duplicate',6)","23505")
        check("SELECT * FROM items ORDER BY a")
        check("SELECT attnum,attisdropped FROM pg_attribute WHERE attrelid='items'::regclass AND attnum>0 ORDER BY attnum")
        if restart:
            check("INSERT INTO items VALUES(1,'again',7) ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("DROP TABLE items")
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
            print(layout, len(actual), 'multiple column drop observations matched PostgreSQL')
