"""Compare partition CHECK merge with PostgreSQL."""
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
                       if e['tag'] in ('E','N')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE TABLE root(a int,CONSTRAINT positive CHECK (a>0)) PARTITION BY LIST(a)")
            check("CREATE TABLE leaf PARTITION OF root(CONSTRAINT cap CHECK(a<9)) DEFAULT")
            check("ALTER TABLE root ADD CONSTRAINT cap CHECK(a<10)","42710")
            check("ALTER TABLE root ADD CONSTRAINT cap CHECK(a<9)")
            check("ALTER TABLE leaf DROP CONSTRAINT cap","42P16")
            check("ALTER TABLE root DROP CONSTRAINT cap,DROP CONSTRAINT missing","42704")
            check("SELECT conname,conislocal,coninhcount FROM pg_constraint WHERE conrelid='leaf'::regclass ORDER BY conname")
            check("ALTER TABLE root DROP CONSTRAINT positive, DROP CONSTRAINT cap")
            check("INSERT INTO root VALUES(-1),(10)")
        check("SELECT * FROM leaf ORDER BY a")
        check("SELECT conname,conislocal,coninhcount FROM pg_constraint WHERE conrelid='leaf'::regclass ORDER BY conname")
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
            print(layout, len(actual), 'partition CHECK merge observations matched PostgreSQL')
