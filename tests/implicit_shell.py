"""Check implicit base type shell creation and notices."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        def declare(prefix):
            check(f"CREATE FUNCTION read_{prefix}(cstring) RETURNS {prefix} AS 'int4in' LANGUAGE internal IMMUTABLE STRICT")
            check(f"CREATE FUNCTION show_{prefix}({prefix}) RETURNS cstring AS 'int4out' LANGUAGE internal IMMUTABLE STRICT")

        if not restart:
            check("BEGIN")
            declare("my_number")
            check("ROLLBACK")
            check("CREATE FUNCTION read_bad(cstring) RETURNS missing_number[] AS 'int4in' LANGUAGE internal IMMUTABLE STRICT", "42704")
            check("CREATE FUNCTION read_bad(cstring) RETURNS missing_number(4) AS 'int4in' LANGUAGE internal IMMUTABLE STRICT", "42704")
            declare("my_number")
        else:
            check("CREATE TYPE my_number (input=read_my_number, output=show_my_number, like=int4)")
            check("CREATE TABLE numbers(n my_number)")
            check("INSERT INTO numbers VALUES ('83')")
            check("SELECT n FROM numbers")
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
            print(layout, len(actual), 'implicit shell observations matched PostgreSQL')
