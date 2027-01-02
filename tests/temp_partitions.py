"""Check temporary partition actions."""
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

        for parent, child in [('DELETE ROWS', 'PRESERVE ROWS'),
                              ('DELETE ROWS', 'DELETE ROWS'), ('DROP', 'PRESERVE ROWS')]:
            check('BEGIN')
            check(f'CREATE TEMP TABLE buckets(k int) PARTITION BY LIST(k) ON COMMIT {parent}')
            check(f'CREATE TEMP TABLE first_leaf PARTITION OF buckets FOR VALUES IN (1) ON COMMIT {child}')
            check('CREATE TEMP TABLE last_leaf PARTITION OF buckets FOR VALUES IN (2) ON COMMIT DROP')
            check('INSERT INTO buckets VALUES (1),(2)')
            check('SELECT * FROM buckets ORDER BY k')
            check('COMMIT')
            check('SELECT * FROM last_leaf', '42P01')
            if parent == 'DROP':
                check('SELECT * FROM buckets', '42P01')
                check('SELECT * FROM first_leaf', '42P01')
            else:
                check('SELECT * FROM buckets')
                check('SELECT * FROM first_leaf')
                check('DROP TABLE buckets')
        check('BEGIN')
        check('CREATE TEMP TABLE ancestor(k int) ON COMMIT DROP')
        check('CREATE TEMP TABLE descendant() INHERITS(ancestor) ON COMMIT DELETE ROWS')
        check('INSERT INTO descendant VALUES (4)')
        check('COMMIT')
        check('SELECT * FROM descendant', '42P01')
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
            print(layout, len(actual), 'temporary partition observations matched PostgreSQL')
