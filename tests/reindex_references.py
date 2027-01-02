"""Verify foreign key links across concurrent replacements."""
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
            check("CREATE TABLE parent_item(id int PRIMARY KEY)")
            check("CREATE TABLE child_item(k int REFERENCES parent_item)")
            check("INSERT INTO parent_item VALUES (1)")
            check("INSERT INTO child_item VALUES (1)")
        for target in ["INDEX CONCURRENTLY parent_item_pkey", "TABLE CONCURRENTLY parent_item"]:
            check("REINDEX " + target)
            check("INSERT INTO child_item VALUES (2)", "23503")
            check("INSERT INTO parent_item VALUES (1)", "23505")
            check("DELETE FROM parent_item", "23503")
            check("SELECT * FROM parent_item")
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
            print(layout, len(actual), 'reindex reference observations matched PostgreSQL')
