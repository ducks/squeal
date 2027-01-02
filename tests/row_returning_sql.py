"""Compare row constructors with PostgreSQL."""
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
            check("CREATE TABLE pairs (first_col text, second_col text)")
            check("CREATE FUNCTION positional(text,text) RETURNS pairs AS 'select $1 as first, $2 as second' LANGUAGE SQL")
            check("CREATE FUNCTION named(a text,b text) RETURNS pairs AS 'select b,a' LANGUAGE SQL")
            check("CREATE FUNCTION wrong() RETURNS pairs AS 'select 1,2,3' LANGUAGE SQL", "42P13")
            check("CREATE FUNCTION short() RETURNS pairs AS 'select 1' LANGUAGE SQL", "42P13")
        check("SELECT positional('a','b'), named('first','second')")
        check("SELECT (positional(NULL,'val')).second_col, (named('A','B')).first_col")
        if restart:
            check("DROP FUNCTION named(text,text)")
            check("DROP FUNCTION positional(text,text)")
            check("DROP TABLE pairs")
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
            print(layout, len(actual), 'row constructor observations matched PostgreSQL')
