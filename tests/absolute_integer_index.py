"""Check integer absolute-value keys."""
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
            check("CREATE TABLE measures(n int)")
            check("INSERT INTO measures VALUES (2), (-2)")
            check("CREATE UNIQUE INDEX magnitude ON measures(abs(n))", "23505")
            check("DELETE FROM measures WHERE n=2")
            check("CREATE UNIQUE INDEX magnitude ON measures(abs(n))")
            check("INSERT INTO measures VALUES (NULL), (NULL)")
        check("INSERT INTO measures VALUES (2)", "23505")
        check("INSERT INTO measures VALUES (-2147483648)", "22003")
        check("REINDEX INDEX CONCURRENTLY magnitude")
        check("INSERT INTO measures VALUES (2)", "23505")
        check("SELECT n FROM measures ORDER BY n")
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
            print(layout, len(actual), 'integer absolute index observations matched PostgreSQL')
