"""Check inherited generated columns and checks."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE prefix(x int)")
            check("CREATE TABLE base(n int CHECK (n>0), twice int GENERATED ALWAYS AS (n*2) STORED)")
            check("CREATE TABLE donor(k int CHECK(k>0), triple int GENERATED ALWAYS AS (k*3) STORED)")
            check("CREATE TABLE merged(LIKE donor INCLUDING ALL) INHERITS(prefix,base)")
            check("INSERT INTO merged(x,n,k) VALUES (4,5,6)")
        check("SELECT * FROM merged")
        check("SELECT * FROM base")
        check("SELECT conname,conislocal,coninhcount FROM pg_constraint WHERE conrelid='merged'::regclass ORDER BY conname")
        check("INSERT INTO merged(x,n,k) VALUES(1,0,1)","23514")
        check("INSERT INTO merged(x,n,k) VALUES(1,1,0)","23514")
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
            print(layout, len(actual), 'inherited definition observations matched PostgreSQL')
