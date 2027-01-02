"""Check local composite actions."""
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

        check("CREATE TYPE pg_temp.pair AS (a int, b text)")
        check("SELECT ROW(2,'right')::pair")
        check("CREATE TYPE pg_temp.pair AS (a int)", "42710")
        with closing(NamedClient(port)) as peer:
            assert error_code(query(peer, "SELECT ROW(1,'left')::pair")) == "42704"
        check("BEGIN")
        check("DROP TYPE pg_temp.pair")
        check("ROLLBACK")
        check("SELECT ROW(3,NULL)::pair")
        check("DROP TYPE pg_temp.pair")
        check("BEGIN")
        check("CREATE TYPE pg_temp.session_record AS (k int)")
        check("PREPARE TRANSACTION 'uses_type'", "0A000")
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
            print(layout, len(actual), 'local composite observations matched PostgreSQL')
