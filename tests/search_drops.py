"""Compare DROP TEXT SEARCH name lookup and notices."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        for kind,installed in [('PARSER','"default"'), ('TEMPLATE','ispell'),
                               ('DICTIONARY','simple'), ('CONFIGURATION','english')]:
            prefix = f'DROP TEXT SEARCH {kind}'
            check(f"{prefix} gone", "42704")
            check(f"{prefix} IF EXISTS gone")
            check(f"{prefix} IF EXISTS nowhere.foo")
            check(f"{prefix} IF EXISTS public.{installed}")
            if native:
                for schema in ['', 'pg_catalog.']:
                    events = query(client, f"{prefix} IF EXISTS {schema}{installed}")
                    assert error_code(events) == "0A000", events
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port, True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), "search drop observations matched PostgreSQL")
