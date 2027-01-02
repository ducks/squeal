"""Compare TABLE set operations with PostgreSQL."""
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
            check("CREATE TABLE base(a bigint,b bigint)")
            check("CREATE TABLE child() INHERITS(base)")
            check("INSERT INTO base VALUES(12,13)")
            check("INSERT INTO child VALUES(10,11)")
            check("VALUES(1,2),(3,4+4),(7,77.7) UNION ALL SELECT 2+2,57 UNION ALL TABLE base")
            check("TABLE base EXCEPT TABLE ONLY base")
            check("SELECT 1 UNION ALL TABLE base","42601")
            check("TABLE base UNION TABLE base ORDER BY a")
        check("TABLE ONLY base UNION ALL TABLE child ORDER BY b DESC")
        if restart:
            check("DROP TABLE child")
            check("DROP TABLE base")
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
            print(layout, len(actual), 'TABLE set operation observations matched PostgreSQL')
