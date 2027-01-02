"""Compare source filters with PostgreSQL."""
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
            check("CREATE TABLE items(k int,v int)")
            check("CREATE TABLE inputs(k int,v int)")
            check("INSERT INTO items SELECT i,0 FROM generate_series(1,200) AS i")
            check("INSERT INTO inputs SELECT i,i FROM generate_series(1,200) AS i")
            check("INSERT INTO inputs VALUES(NULL,1)")
        check("UPDATE items SET v=inputs.v FROM inputs WHERE inputs.k=10 AND inputs.k=items.k RETURNING items.k,items.v")
        check("UPDATE items t SET v=s.v FROM inputs s WHERE 25=s.k AND s.k=t.k RETURNING t.k,t.v")
        check("UPDATE items SET v=inputs.v FROM inputs WHERE inputs.k=999 AND inputs.k=items.k")
        check("SELECT k,v FROM items WHERE v<>0 ORDER BY 1")
        if restart:
            check("DROP TABLE items,inputs")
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
            print(layout, len(actual), 'source filter observations matched PostgreSQL')
