"""Compare verbose nextvals with PostgreSQL."""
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
            check("INSERT INTO levels VALUES (3,8),(1,10),(2,9)")
            check("CREATE INDEX levels_key ON levels(k)")
            check("CREATE SEQUENCE lasting START 6")
        check("CREATE TEMP SEQUENCE local_seq START 3 INCREMENT 2")
        check("EXPLAIN (VERBOSE,COSTS OFF) SELECT k,nextval('local_seq') FROM levels ORDER BY n LIMIT 2")
        check("SELECT currval('local_seq')","55000")
        check("SET enable_seqscan = off")
        check("EXPLAIN (VERBOSE,COSTS OFF) SELECT k,n,nextval('lasting') FROM levels ORDER BY k LIMIT 2")
        check("SELECT currval('lasting')","55000")
        check("SELECT k,n,nextval('lasting') FROM levels ORDER BY k LIMIT 1")
        if restart:
            check("DROP TABLE levels")
            check("DROP SEQUENCE lasting")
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
            print(layout, len(actual), 'verbose nextval observations matched PostgreSQL')
