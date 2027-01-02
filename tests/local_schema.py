"""Check local schema actions."""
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

        check("SET search_path TO 'pg_temp'")
        check("BEGIN")
        check("SELECT current_schema() ~ '^pg_temp_'")
        check("PREPARE TRANSACTION 'schema_activated'", "0A000")
        check("RESET search_path")
        check("SELECT current_schema()")
        check("CREATE TEMP TABLE local_schema_probe(n int)")
        check("SET search_path TO pg_temp, public")
        check("SELECT current_schema() ~ '^pg_temp_'")
        check("SET search_path TO public, pg_temp")
        check("SELECT current_schema()")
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
            print(layout, len(actual), 'local schema observations matched PostgreSQL')
