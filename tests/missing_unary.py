"""Check missing unary actions."""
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
            details = [(e['fields']['M'], e['fields'].get('P'), e['fields'].get('H')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        check("SELECT not_a_routine(34)", "42883")
        check("SELECT absent_name('text')", "42883")
        check("SET search_path = pg_temp, public")
        check("CREATE DOMAIN pg_temp.shortcode AS text CHECK (VALUE <> '')")
        check("SELECT shortcode('')", "42883")
        check("SELECT pg_temp.shortcode('ok')")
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
            print(layout, len(actual), 'missing unary observations matched PostgreSQL')
