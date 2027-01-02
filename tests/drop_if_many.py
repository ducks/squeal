"""Check conditional multi-table drops."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] in ('E','N')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE left_side(a int)")
            check("CREATE TABLE right_side(a int)")
            check("CREATE VIEW wrong_kind AS SELECT * FROM right_side")
            check("DROP TABLE IF EXISTS left_side,wrong_kind", "42809")
            check("SELECT * FROM left_side")
            check("DROP VIEW wrong_kind")
            check("DROP TABLE IF EXISTS left_side,missing_one,right_side,missing_two")
        check("DROP TABLE IF EXISTS left_side,right_side")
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
            print(layout, len(actual), 'conditional multi-drop observations matched PostgreSQL')
