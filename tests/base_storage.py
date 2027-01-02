"""Compare base type storage changes."""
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
            check("CREATE TYPE letter")
            check("ALTER TYPE letter SET (storage = extended)", "42704")
            check("CREATE FUNCTION letterin(cstring) RETURNS letter AS 'textin' LANGUAGE internal STRICT IMMUTABLE")
            check("CREATE FUNCTION letterout(letter) RETURNS cstring AS 'textout' LANGUAGE internal STRICT IMMUTABLE")
            check("CREATE TYPE letter (input=letterin,output=letterout,alignment=int4)")
            check("ALTER TYPE letter SET (storage = main)")
            check("SELECT typstorage FROM pg_type WHERE typname='letter'")
            check("ALTER TYPE letter SET (storage = plain)", "42P17")
            check("ALTER TYPE letter SET (storage = extended)")
        check("SELECT typstorage FROM pg_type WHERE typname='letter'")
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
            print(layout, len(actual), 'base storage observations matched PostgreSQL')
