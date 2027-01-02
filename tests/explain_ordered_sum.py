"""Compare ordered sum planss with PostgreSQL."""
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
            check("CREATE TABLE levels(k int, n int)")
            check("INSERT INTO levels VALUES (3,8),(1,10),(2,9),(2,1),(2,1),(3,NULL),(NULL,3)")
            check("CREATE INDEX levels_group ON levels(k,n)")
            check("INSERT INTO levels VALUES (4,NULL),(1,-2),(NULL,NULL)")
        check("SET enable_seqscan = off")
        check("SET enable_hashagg = off")
        check("EXPLAIN (VERBOSE,COSTS OFF) SELECT k,sum(n) FROM levels GROUP BY k ORDER BY k LIMIT 3")
        check("EXPLAIN (VERBOSE,COSTS OFF) SELECT sum(n),sum(n)+random()*0 FROM levels GROUP BY k ORDER BY k LIMIT 2")
        if restart:
            check("DROP TABLE levels")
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
            print(layout, len(actual), 'ordered sum plans observations matched PostgreSQL')
