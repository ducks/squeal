"""Compare conflict name binding with PostgreSQL."""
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
            details = [tuple(e['fields'].get(k) for k in ('M','P','H','D')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TYPE count_value")
            check("CREATE FUNCTION read_count(cstring) RETURNS count_value AS 'int4in' LANGUAGE internal IMMUTABLE STRICT")
            check("CREATE FUNCTION show_count(count_value) RETURNS cstring AS 'int4out' LANGUAGE internal IMMUTABLE STRICT")
            check("CREATE TYPE count_value(input=read_count, output=show_count, like=int4)")
        check("DROP FUNCTION read_count(cstring)", "2BP01")
        check("DROP FUNCTION show_count(count_value)", "2BP01")
        check("DROP TYPE count_value", "2BP01")
        if restart:
            check("DROP TYPE count_value CASCADE")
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
            print(layout, len(actual), 'base type dependency observations matched PostgreSQL')
