"""Compare disallowed modifiers on base type arguments."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C'], e['fields'].get('P')) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE FUNCTION read_my_number(cstring) RETURNS my_number AS 'int4in' LANGUAGE internal IMMUTABLE STRICT")
            check("CREATE FUNCTION show_my_number(my_number) RETURNS cstring AS 'int4out' LANGUAGE internal IMMUTABLE STRICT")
        def invalid():
            check("CREATE FUNCTION has_mod(my_number(5)) RETURNS int LANGUAGE SQL AS 'SELECT 1'", "42601")
            check("CREATE FUNCTION get_mod() RETURNS my_number(5) LANGUAGE SQL AS 'SELECT NULL'", "42601")
        if not restart:
            invalid()
            check("CREATE TYPE my_number (input=read_my_number, output=show_my_number, like=int4)")
        invalid()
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
            print(layout, len(actual), 'routine modifier observations matched PostgreSQL')
