"""Compare range substring with PostgreSQL."""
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
            check("CREATE TABLE mixed(n int, label text) PARTITION BY RANGE ((n+2), substr(label, 2, 2))")
            check("CREATE TABLE child() INHERITS (mixed)", "42809")
            check("INSERT INTO mixed VALUES(1,'aηβxyz')", "23514")
            check("CREATE TABLE leaf PARTITION OF mixed FOR VALUES FROM (-1, 'ab') TO (2, 'ce')")
            check("INSERT INTO mixed VALUES (-3, 'αabxx'), (-2, 'b'), (0, 'qcd!')")
        check("SELECT pg_get_partkeydef('mixed'::regclass)")
        check("SELECT pg_get_partition_constraintdef('leaf'::regclass)")
        check("SELECT * FROM leaf ORDER BY n")
        check("INSERT INTO mixed VALUES (0, 'zce!')", "23514")
        check("INSERT INTO mixed VALUES (-3,NULL)", "23514")
        check("INSERT INTO leaf VALUES (0,'zcg!')", "23514")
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
            print(layout, len(actual), 'range substring observations matched PostgreSQL')
