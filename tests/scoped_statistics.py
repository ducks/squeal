"""Check scoped statistics."""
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
            check("CREATE TABLE source(a int,b int)")
            check("CREATE STATISTICS orig ON a,b FROM source")
            check("CREATE SCHEMA staging")
            check("SET search_path = staging,public")
            check("CREATE TABLE source(LIKE source INCLUDING ALL)")
        check("SET search_path = staging,public")
        for path in ["staging,public","public,staging"]:
            check(f"SET search_path = {path}")
            check("SELECT stxname,stxnamespace::regnamespace,stxrelid::regclass::text,pg_table_is_visible(stxrelid) FROM pg_statistic_ext ORDER BY stxname")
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
            print(layout, len(actual), 'scoped statistics observations matched PostgreSQL')
