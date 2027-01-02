"""Compare named arbiters with PostgreSQL."""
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
                       if e['tag'] == 'E' and code in ('23505', '23P01', '42704', '42809')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(a int PRIMARY KEY,b int UNIQUE,c box,EXCLUDE USING gist(c WITH &&))")
            check("CREATE UNIQUE INDEX plain_idx ON items(a,b)")
            check("INSERT INTO items VALUES(1,2,'((1,1),(0,0))')")
            check("INSERT INTO items VALUES(1,4,NULL) ON CONFLICT ON CONSTRAINT items_pkey DO UPDATE SET b=excluded.b RETURNING *")
            check("INSERT INTO items VALUES(3,4,NULL) ON CONFLICT ON CONSTRAINT items_b_key DO NOTHING")
            check("INSERT INTO items VALUES(3,4,NULL) ON CONFLICT ON CONSTRAINT items_c_excl DO NOTHING","23505")
            check("INSERT INTO items VALUES(3,5,'((2,1),(0,0))') ON CONFLICT ON CONSTRAINT items_b_key DO NOTHING","23P01")
            check("INSERT INTO items VALUES(3,5,NULL) ON CONFLICT ON CONSTRAINT plain_idx DO NOTHING","42704")
            check("INSERT INTO items VALUES(3,5,NULL) ON CONFLICT ON CONSTRAINT items_c_excl DO UPDATE SET b=excluded.b","42809")
            check("INSERT INTO items VALUES(3,5,'((2,1),(0,0))'),(4,6,NULL),(5,7,'((4,4),(3,3))') "
                  "ON CONFLICT ON CONSTRAINT items_c_excl DO NOTHING RETURNING *")
        check("INSERT INTO items VALUES(9,9,'((1,3),(0,0))') ON CONFLICT ON CONSTRAINT items_c_excl DO NOTHING RETURNING *")
        check("SELECT * FROM items ORDER BY a")
        if restart:
            check("INSERT INTO items VALUES(8,4,NULL) ON CONFLICT ON CONSTRAINT items_b_key DO UPDATE SET a=excluded.a RETURNING *")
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
            print(layout, len(actual), 'named arbiter observations matched PostgreSQL')
