"""Check point containment envelopes."""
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
            check("CREATE TABLE coords(id int,p point)")
            check("INSERT INTO coords VALUES (1,'0,1'),(2,'-5,4'),(3,'3,-4'),"
                  "(4,'0,-1'),(5,'2,-6'),(6,'1e-250,1'),(7,'1e300,Infinity'),"
                  "(8,'Infinity,1e300'),(9,'NaN,NaN'),(10,'2,5'),(11,NULL)")
            check("CREATE INDEX coords_xy ON coords USING gist(p)")
        for sequential in [True,False]:
            check(f"SET enable_seqscan={sequential}")
            check(f"SET enable_indexscan={not sequential}")
            check("SET enable_bitmapscan=off")
            for term in ["p <@ polygon '(0,0),(0,6),(6,6),(3,3),(6,0),(0,0)'",
                         "p <@ circle '<(3,3),4>'", "box '(6,6),(0,0)' @> p"]:
                sql = f"SELECT count(*) FROM coords WHERE {term}"
                check("EXPLAIN (COSTS OFF) "+sql)
                check(sql)
                check(f"SELECT id FROM coords WHERE {term} ORDER BY id")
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
            print(layout, len(actual), 'point region observations matched PostgreSQL')
