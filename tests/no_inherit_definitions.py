"""Check NO INHERIT declarations."""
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
            check("CREATE TABLE original(k int CHECK(k>0) NO INHERIT,v int NOT NULL NO INHERIT)")
            check("CREATE TABLE copied(LIKE original INCLUDING ALL)")
            check("CREATE TABLE child() INHERITS(original)")
            check("INSERT INTO child VALUES(-1,NULL)")
            check("CREATE TABLE rejected(LIKE original INCLUDING ALL) PARTITION BY LIST(k)", "0A000")
            check("CREATE TABLE onecheck(a int CHECK(a>0) NO INHERIT)")
            check("CREATE TABLE rejected(LIKE onecheck INCLUDING ALL) PARTITION BY LIST(a)", "42P16")
        check("INSERT INTO copied VALUES (-1,1)", "23514")
        check("SELECT conname,connoinherit FROM pg_constraint WHERE conrelid='copied'::regclass ORDER BY conname")
        check("SELECT * FROM child")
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
            print(layout, len(actual), 'NO INHERIT observations matched PostgreSQL')
