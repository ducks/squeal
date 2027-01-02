"""Compare composite results with user-defined base types."""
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

        if not restart:
            check("CREATE FUNCTION read_my_number(cstring) RETURNS my_number AS 'int4in' LANGUAGE internal IMMUTABLE STRICT")
            check("CREATE FUNCTION show_my_number(my_number) RETURNS cstring AS 'int4out' LANGUAGE internal IMMUTABLE STRICT")
            check("CREATE TYPE my_number (input=read_my_number, output=show_my_number, like=int4)")
            check("CREATE TYPE pair AS (k text, v my_number)")
            check("CREATE TABLE items(k text, v my_number)")
            check("INSERT INTO items VALUES ('example','87'),('empty',NULL)")
            check("CREATE FUNCTION pairs() RETURNS SETOF pair LANGUAGE SQL AS 'SELECT * FROM items'")
        check("SELECT * FROM pairs()")
        if restart:
            check("DROP TYPE pair CASCADE")
            check("DROP TABLE items")
            check("CREATE TYPE retained AS (v my_number)")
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
            print(layout, len(actual), 'base composite observations matched PostgreSQL')
