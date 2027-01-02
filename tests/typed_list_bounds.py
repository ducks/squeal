"""Compare typed LIST bounds with PostgreSQL."""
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
            check("CREATE TABLE flags(i bool) PARTITION BY LIST(i)")
            check("CREATE TABLE yes PARTITION OF flags FOR VALUES IN (true)")
            check("CREATE TABLE nope PARTITION OF flags FOR VALUES IN ('a' > 'b')")
            check("INSERT INTO flags VALUES (true), (false)")
            check("CREATE TABLE prices(i money) PARTITION BY LIST(i)")
            check("CREATE TABLE cheap PARTITION OF prices FOR VALUES IN (5)")
            check("CREATE TABLE middle PARTITION OF prices FOR VALUES IN ('9.25')")
            check("CREATE TABLE high PARTITION OF prices FOR VALUES IN (to_char(12,'99')::int)")
            check("INSERT INTO prices VALUES ('5.00'), ('9.25'), ('12')")
            check("CREATE TABLE large(i bigint) PARTITION BY LIST(i)")
            check("CREATE TABLE large_a PARTITION OF large FOR VALUES IN (10)")
            check("INSERT INTO large VALUES (10)")
        check("CREATE TABLE invalid PARTITION OF flags FOR VALUES IN (1)", "42804")
        check("CREATE TABLE conflict PARTITION OF large FOR VALUES IN ('10')", "42P17")
        for child in ("yes","nope","cheap","middle","high","large_a"):
            check(f"SELECT * FROM {child}")
            check(f"SELECT pg_get_partition_constraintdef('{child}'::regclass)")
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
            print(layout, len(actual), 'typed LIST bounds observations matched PostgreSQL')
