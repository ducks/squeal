"""Check spatial null keys."""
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
            check("CREATE TABLE coords(id int,p point,b box)")
            check("INSERT INTO coords VALUES (1,'0,1',NULL),(2,NULL,'(1,2),(2,3)'),"
                  "(3,'3,-4','(4,5),(5,6)'),(4,NULL,NULL)")
            check("CREATE INDEX coords_xy ON coords USING gist(p)")
            check("CREATE INDEX coords_box ON coords USING gist(b)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        for key in ['p','b']:
            for sql in [f"SELECT count(*) FROM coords WHERE {key} IS NULL",
                        f"SELECT {key} FROM coords WHERE {key} IS NULL",
                        f"SELECT id FROM coords WHERE {key} IS NULL ORDER BY id",
                        f"SELECT {key} FROM coords WHERE {key} IS NOT NULL ORDER BY {key} <-> point '0,0'",
                        f"SELECT {key} FROM coords ORDER BY {key} <-> point '0,0'"]:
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
            print(layout, len(actual), 'spatial null observations matched PostgreSQL')
