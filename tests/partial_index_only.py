"""Compare partial index-only scans with PostgreSQL."""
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
            check("CREATE TABLE parts (k int, tag name)")
            check("INSERT INTO parts VALUES (1,'AC'),(2,'C'),(1,'B'),(1,'A'),(1,NULL)")
            check("CREATE INDEX early ON parts(k) WHERE tag < 'B'")
            check("INSERT INTO parts VALUES (2,'AB'),(3,'DD')")
        check("SET enable_seqscan = off")
        check("SET enable_bitmapscan = off")
        check("EXPLAIN (COSTS OFF) SELECT k FROM parts WHERE k = 1 AND tag < 'B'")
        check("SELECT k FROM parts WHERE k = 1 AND tag < 'B'")
        check("SELECT k FROM parts WHERE k > 0 AND tag < 'B' ORDER BY k DESC")
        check("SELECT k FROM parts WHERE k > 0 AND tag < 'B' ORDER BY k DESC LIMIT 2")
        check("SELECT k FROM parts WHERE k > 0 AND tag < 'AC' ORDER BY k")
        if restart:
            check("INSERT INTO parts VALUES (NULL, 'A')")
            check("SELECT k FROM parts WHERE k > 0 AND tag < 'B' ORDER BY k DESC")
            check("DROP TABLE parts")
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
            print(layout, len(actual), 'partial index-only scan observations matched PostgreSQL')
