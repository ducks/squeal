"""Compare partition SQL key with PostgreSQL."""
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
            check("CREATE FUNCTION shift(x int) RETURNS int LANGUAGE SQL AS $$ SELECT x+7 $$")
            check("CREATE FUNCTION step(int) RETURNS int LANGUAGE SQL AS $$ SELECT $1+1 $$ IMMUTABLE")
            check("CREATE TABLE folded(k int, v int) PARTITION BY RANGE(shift(k),step(v))")
            check("CREATE TABLE shifted PARTITION OF folded FOR VALUES FROM (8,1) TO (10,1)")
            check("INSERT INTO folded VALUES (1,0),(2,2)")
        check("DROP FUNCTION shift(int)", "2BP01")
        check("SELECT pg_get_partkeydef('folded'::regclass)")
        check("SELECT * FROM shifted ORDER BY k")
        check("INSERT INTO folded VALUES (3,0)", "23514")
        if restart:
            check("DROP TABLE folded")
            check("DROP FUNCTION shift(int)")
            check("DROP FUNCTION step(int)")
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
            print(layout, len(actual), 'partition SQL key observations matched PostgreSQL')
