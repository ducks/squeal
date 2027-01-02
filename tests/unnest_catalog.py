"""Compare unnest operators with PostgreSQL."""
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
            check("CREATE OPERATOR |@| (PROCEDURE=unnest,RIGHTARG=anyarray)")
            check("CREATE OPERATOR #@# (FUNCTION=unnest,RIGHTARG=anyarray)")
        check("SELECT proname,prosrc,proretset,proisstrict,provolatile,prorettype::int,proargtypes FROM pg_proc WHERE oid=2331")
        check("SELECT description FROM pg_description WHERE classoid=1255 AND objoid=2331")
        check("SELECT |@| ARRAY[2,5,8]")
        check("SELECT #@# ARRAY['a','b'] AS item")
        check("SELECT |@| ARRAY[1,NULL],generate_series(1,3)")
        check("SELECT (|@| ARRAY[4,3]) + 1")
        if restart:
            check("DROP OPERATOR |@| (NONE,anyarray)")
            check("DROP OPERATOR #@# (NONE,anyarray)")
            check("SELECT |@| ARRAY[1,2]", "42883")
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
            print(layout, len(actual), 'unnest operator observations matched PostgreSQL')
