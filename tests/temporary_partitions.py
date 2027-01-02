"""Compare temporary partition with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE TABLE persistent(i int) PARTITION BY RANGE(i)")
        check("CREATE TEMP TABLE scratch(k int) PARTITION BY LIST(k)")
        check("CREATE TABLE wrong PARTITION OF scratch FOR VALUES IN ('a')","42809")
        check("CREATE TEMP TABLE wrong PARTITION OF persistent FOR VALUES FROM (1) TO (10)","42809")
        check("CREATE TEMP TABLE one PARTITION OF scratch FOR VALUES IN (1)")
        check("CREATE TEMP TABLE rest PARTITION OF scratch DEFAULT")
        check("INSERT INTO scratch VALUES(1),(2),(3)")
        check("SELECT * FROM one")
        check("SELECT * FROM rest ORDER BY k")
        check("BEGIN")
        check("DROP TABLE scratch")
        check("ROLLBACK")
        check("SELECT * FROM scratch ORDER BY k")
        if restart:
            check("DROP TABLE scratch")
            check("DROP TABLE persistent")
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
            print(layout, len(actual), 'temporary partition observations matched PostgreSQL')
