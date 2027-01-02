"""Check ordered scalar subqueries."""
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
            check("CREATE TABLE objects(id int, v polygon)")
            check("INSERT INTO objects VALUES (4,'(4,4),(4,5),(5,4)'),"
                  "(8,'(8,8),(8,9),(9,8)'),(1,'(1,1),(1,2),(2,1)')")
            check("CREATE INDEX object_regions ON objects USING gist(v)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        sql = ("SELECT point(x,x), (SELECT v FROM objects ORDER BY v <-> point(x,x) LIMIT 1) "
               "FROM generate_series(1,9,2) x")
        check("EXPLAIN (COSTS OFF) "+sql)
        check(sql)
        check("SELECT x, (SELECT id FROM objects o ORDER BY v <-> point(x.x,x.x) LIMIT 1) "
              "FROM generate_series(1,9,2) x")
        check("SELECT id, (SELECT id FROM objects ORDER BY id LIMIT 1) FROM generate_series(3,5) id")
        check("SELECT x, (SELECT id AS x FROM objects ORDER BY x DESC LIMIT 1) "
              "FROM generate_series(3,5) x")
        check("SELECT x, (SELECT id FROM objects ORDER BY v <-> point(y,y) LIMIT 1) "
              "FROM generate_series(1,3) x", "42703")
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
            print(layout, len(actual), 'ordered scalar observations matched PostgreSQL')
