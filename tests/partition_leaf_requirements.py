"""Compare partition leaf requirements with PostgreSQL."""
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
            check("CREATE TABLE root(a int DEFAULT 1,b int NOT NULL DEFAULT 0) PARTITION BY LIST(a)")
            check("CREATE TABLE leaf PARTITION OF root(a NOT NULL,b DEFAULT 1) FOR VALUES IN (1)")
            check("INSERT INTO root(a) VALUES(1)")
            check("INSERT INTO leaf(a) VALUES(1)")
        check("INSERT INTO root(b) VALUES(NULL)","23502")
        check("INSERT INTO root(a,b) VALUES (1,3),(1,NULL)","23502")
        check("INSERT INTO leaf(a,b) VALUES (1,NULL)","23502")
        check("SELECT * FROM root ORDER BY b")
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
            print(layout, len(actual), 'partition leaf requirements observations matched PostgreSQL')
