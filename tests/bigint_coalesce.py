"""Compare bigint COALESCE indexes with PostgreSQL."""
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
            check("CREATE TABLE items(a bigint,b int)")
            check("CREATE UNIQUE INDEX fallback ON items(coalesce(a,0))")
            check("INSERT INTO items VALUES(NULL,1)")
            check("INSERT INTO items VALUES(0,2)","23505")
            check("INSERT INTO items VALUES(4294967296,3),(9223372036854775807,4)")
            check("INSERT INTO items VALUES(9223372036854775807,5)","23505")
            check("CREATE UNIQUE INDEX negative ON items(coalesce(a,-17),b)")
            check("INSERT INTO items VALUES(-17,1)", "23505")
        check("SELECT * FROM items ORDER BY b")
        check("SELECT pg_get_indexdef('fallback'::regclass)")
        check("SELECT pg_get_indexdef('negative'::regclass)")
        if restart:
            check("INSERT INTO items VALUES(0,1)", "23505")
            check("INSERT INTO items VALUES(-17,1)", "23505")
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
            print(layout, len(actual), 'bigint COALESCE observations matched PostgreSQL')
