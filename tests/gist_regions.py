"""Check GiST region rechecks."""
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
            check("CREATE TABLE regions(id int,c circle,g polygon)")
            check("INSERT INTO regions VALUES (1,'<(4,4),3.8>','(0,6),(6,6),(6,0)'),"
                  "(2,'<(0.5,1),0.1>','(0,1),(1,2),(1,1)'),"
                  "(3,'<(0,0),0.4>','(-1,-1),(0,2),(1,-1)'),(4,NULL,NULL)")
            check("CREATE INDEX c_idx ON regions USING gist(c)")
            check("CREATE INDEX g_idx ON regions USING gist(g)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        for sql in ["SELECT g FROM regions ORDER BY g <-> point '0,0' LIMIT 3",
                    "SELECT circle_center(c), round(radius(c)) FROM regions ORDER BY c <-> point '0,0' LIMIT 3",
                    "SELECT id FROM regions ORDER BY c <-> point '2,2'",
                    "SELECT id FROM regions ORDER BY g <-> point '3,2'"]:
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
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
            print(layout, len(actual), 'GiST region observations matched PostgreSQL')
