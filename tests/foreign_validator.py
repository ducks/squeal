"""Check foreign validator."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE FOREIGN DATA WRAPPER demo VALIDATOR pg_catalog.postgresql_fdw_validator")
            check("CREATE SERVER sample FOREIGN DATA WRAPPER demo")
            check("CREATE FOREIGN TABLE empty_foreign() SERVER sample")
        check("SELECT fdwvalidator FROM pg_foreign_data_wrapper WHERE fdwname='demo'")
        check("SELECT relkind, relam, relnatts FROM pg_class WHERE relname='empty_foreign'")
        check("SELECT * FROM empty_foreign", "55000")
        if restart:
            check("DROP FOREIGN DATA WRAPPER demo CASCADE")
            check("CREATE FOREIGN DATA WRAPPER demo")
            check("SELECT fdwvalidator FROM pg_foreign_data_wrapper WHERE fdwname='demo'")
            check("DROP FOREIGN DATA WRAPPER demo")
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
            print(layout, len(actual), 'foreign validator observations matched PostgreSQL')
