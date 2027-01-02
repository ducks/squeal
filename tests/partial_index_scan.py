"""Compare partial integer index scans with PostgreSQL."""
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
            check("CREATE TABLE edges (k int, n int)")
            check("INSERT INTO edges VALUES (9,1),(3,2),(8,3),(1,4),(4,5),(5,6),(10,7),(NULL,8)")
            check("CREATE INDEX edge_keys ON edges(k) WHERE k < 4 OR k > 7")
            check("INSERT INTO edges VALUES (2,9),(6,10)")
        check("SET enable_seqscan = off")
        check("SET enable_bitmapscan = off")
        check("SELECT * FROM edges WHERE k < 3")
        check("SELECT * FROM edges WHERE k >= 9")
        check("SELECT * FROM edges WHERE k < 4 ORDER BY k DESC")
        check("EXPLAIN (COSTS OFF) SELECT * FROM edges WHERE k > 7")
        check("SELECT * FROM edges WHERE k <= 4 ORDER BY k")
        check("SELECT * FROM edges WHERE n > 3 AND (k < 4 OR k = 5) ORDER BY k")
        if restart:
            check("DROP TABLE edges")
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
            print(layout, len(actual), 'partial integer index scan observations matched PostgreSQL')
