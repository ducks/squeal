"""Compare COALESCE conflict inference with PostgreSQL."""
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

        update = " ON CONFLICT(coalesce(a,0)) DO UPDATE SET b=excluded.b RETURNING *"
        if not restart:
            check("CREATE TABLE items(a bigint,b text)")
            check("CREATE UNIQUE INDEX fallback ON items(coalesce(a,0))")
            check("INSERT INTO items VALUES(NULL,'one')")
            check("INSERT INTO items VALUES(NULL,'skip') ON CONFLICT(coalesce(a,0)) DO NOTHING")
            check("INSERT INTO items VALUES(0,'two')" + update)
            check("INSERT INTO items VALUES(0,'bad') ON CONFLICT(coalesce(a,-1)) DO NOTHING","42P10")
            check("INSERT INTO items VALUES(0,'bad') ON CONFLICT(a) DO NOTHING","42P10")
            check("INSERT INTO items VALUES(4294967296,'big')" + update)
            check("CREATE TABLE words(n int,s text)")
            check("CREATE UNIQUE INDEX folded ON words(coalesce(n,-1),lower(s))")
            check("INSERT INTO words VALUES(NULL,'apple')")
            check("INSERT INTO words VALUES(-1,'Apple') ON CONFLICT(lower(s),coalesce(n,-1)) DO NOTHING RETURNING *")
        check("SELECT * FROM items ORDER BY b")
        check("SELECT * FROM words")
        if restart:
            check("INSERT INTO items VALUES(NULL,'again')" + update)
            check("DROP TABLE items,words")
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
            print(layout, len(actual), 'COALESCE inference observations matched PostgreSQL')
