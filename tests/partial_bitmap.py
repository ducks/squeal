"""Compare partial bitmap scans with PostgreSQL."""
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
            check("CREATE TABLE parts (k int, j int, tag name)")
            check("INSERT INTO parts VALUES (1,5,'AC'),(2,0,'C'),(1,0,'B'),(1,0,'A'),(1,5,NULL)")
            check("CREATE INDEX early ON parts(k) WHERE tag < 'B'")
            check("CREATE INDEX small ON parts(j) WHERE j < 4 OR j > 12")
            check("INSERT INTO parts VALUES (2,0,'AB'),(3,1,'DD')")
        check("SET enable_seqscan = off")
        check("SET enable_indexscan = off")
        sql = "SELECT k FROM parts WHERE k = 1 AND tag < 'B'"
        check("EXPLAIN (COSTS OFF) " + sql)
        check(sql)
        for condition in ("(k = 1 OR j = 0) AND tag < 'B'", "(k = 1 AND tag < 'B') OR j = 0",
                          "j = 0 OR (tag < 'B' AND k = 1)", "(k = 1 OR j = 0) AND tag = 'A'",
                          "k = 1 OR j = 0"):
            check("SELECT * FROM parts WHERE " + condition + " ORDER BY k,j,tag")
            check("SELECT count(*) FROM parts WHERE " + condition)
        if restart:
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
            print(layout, len(actual), 'partial bitmap scan observations matched PostgreSQL')
