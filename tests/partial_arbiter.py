"""Compare partial unique arbiters with PostgreSQL."""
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
            check("CREATE TABLE items(key int,data text)")
            check("CREATE UNIQUE INDEX suffix_idx ON items(key) WHERE data LIKE '%end'")
            check("INSERT INTO items VALUES(1,'free'),(1,'weekend')")
            check("INSERT INTO items VALUES(1,'append') ON CONFLICT(key) WHERE data LIKE '%end' "
                  "DO UPDATE SET data=excluded.data RETURNING *")
            check("INSERT INTO items AS t VALUES(1,'tend') ON CONFLICT(key) WHERE data LIKE '%end' "
                  "AND t.data='unused' DO NOTHING RETURNING *")
            check("INSERT INTO items VALUES(1,'free') ON CONFLICT(key) WHERE data LIKE '%end' DO NOTHING RETURNING *")
            check("INSERT INTO items VALUES(1,'end') ON CONFLICT(key) DO NOTHING", "42P10")
            check("INSERT INTO items VALUES(1,'end') ON CONFLICT(key) WHERE data LIKE '%end' OR key=1 DO NOTHING", "42P10")
            check("INSERT INTO items VALUES(1,'end') ON CONFLICT(data) WHERE data LIKE '%end' DO NOTHING", "42P10")
            check("INSERT INTO items VALUES(1,'end') ON CONFLICT(key) WHERE missing=1 DO NOTHING", "42703")
        check("SELECT * FROM items ORDER BY key,data")
        if restart:
            check("INSERT INTO items VALUES(1,'bend') ON CONFLICT(key) WHERE items.data LIKE '%end' DO NOTHING RETURNING *")
            check("CREATE UNIQUE INDEX all_data ON items(key,data)", "23505")
            check("CREATE UNIQUE INDEX all_keys ON items(key,data) WHERE data='append'")
            check("INSERT INTO items VALUES(1,'append') ON CONFLICT(key,data) WHERE data='append' DO NOTHING RETURNING *")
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
            print(layout, len(actual), 'partial unique arbiter observations matched PostgreSQL')
