"""Compare domain null."""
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
            check("CREATE TYPE payload AS (v int)")
            check("CREATE DOMAIN wrapper AS payload DEFAULT NULL")
            check("SELECT pg_get_expr(typdefaultbin,0) FROM pg_type WHERE oid='wrapper'::regtype")
            check("ALTER TYPE payload ALTER ATTRIBUTE v TYPE text CASCADE")
        check("SELECT pg_get_expr(typdefaultbin,0) FROM pg_type WHERE oid='wrapper'::regtype")
        check("SELECT ('(hello)'::payload).v")
        if restart:
            check("ALTER TYPE payload ALTER ATTRIBUTE v TYPE int RESTRICT")
            check("SELECT ('(33)'::payload).v")
            check("DROP DOMAIN wrapper")
            check("DROP TYPE payload")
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
            print(layout, len(actual), 'domain_null observations matched PostgreSQL')
