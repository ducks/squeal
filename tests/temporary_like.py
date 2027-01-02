"""Compare temporary LIKEs with PostgreSQL."""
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
            check("CREATE TABLE base(k int NOT NULL, tag text DEFAULT 'x')")
            check("INSERT INTO base VALUES(1)")
            check("CREATE TABLE original(k text COMPRESSION pglz)")
        check("CREATE TEMP TABLE compressed (LIKE public.original INCLUDING COMPRESSION)")
        check("SELECT attcompression FROM pg_attribute WHERE attrelid='compressed'::regclass AND attnum=1")
        check("CREATE TEMP TABLE shadow (LIKE base)")
        check("SELECT * FROM shadow")
        check("INSERT INTO shadow(k) VALUES(3)")
        check("SELECT * FROM shadow")
        check("INSERT INTO shadow VALUES(NULL,'z')","23502")
        check("CREATE TEMP TABLE base(label text)")
        check("CREATE TEMP TABLE fresh (LIKE public.base)")
        check("SELECT k,tag FROM fresh")
        check("CREATE TEMP TABLE local_copy (LIKE base)")
        check("SELECT label FROM local_copy")
        check("BEGIN")
        check("CREATE TABLE transient(i int)")
        check("CREATE TEMP TABLE clone (LIKE transient)")
        check("SELECT i FROM clone")
        check("ROLLBACK")
        check("SELECT * FROM clone","42P01")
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
            print(layout, len(actual), 'temporary LIKE observations matched PostgreSQL')
