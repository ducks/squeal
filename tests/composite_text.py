"""Compare composite text."""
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
            check("CREATE TYPE metric AS (number int, message text)")
            check("CREATE TABLE events(item metric)")
            check(r'''INSERT INTO events VALUES ('(1,"hello, ""world""")'), ('(2,)'), ('(3,"")'), ('(,escaped\,value)')''')
            check("CREATE FUNCTION as_metric(x text) RETURNS metric LANGUAGE SQL IMMUTABLE AS 'SELECT x::metric'")
            check("CREATE FUNCTION as_text(x metric) RETURNS text LANGUAGE SQL IMMUTABLE AS 'SELECT x::text'")
        check("SELECT item::text, (item).message FROM events")
        check(r"SELECT as_metric('(5,\\x4649584d45)')")
        check(r"SELECT as_text('(7,\\x4649584d45)')")
        check("SELECT '(3)'::metric", "22P02")
        check("SELECT '(1,2,3)'::metric", "22P02")
        check("SELECT '(1,t)junk'::metric", "22P02")
        check("SELECT '(1,hi'::metric", "22P02")
        check("SELECT 'no parentheses'::metric", "22P02")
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
            print(layout, len(actual), 'composite_text observations matched PostgreSQL')
