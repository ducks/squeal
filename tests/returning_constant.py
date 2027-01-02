"""Compare INSERT RETURNING constants with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(a int,b text) PARTITION BY LIST(a)")
            check("CREATE TABLE low PARTITION OF items FOR VALUES IN (1)")
            check("CREATE TABLE high PARTITION OF items FOR VALUES IN (2)")
            check("CREATE FUNCTION skip_row() RETURNS trigger LANGUAGE plpgsql "
                  "AS $$BEGIN RETURN NULL; END$$")
            check("CREATE TRIGGER skip_insert BEFORE INSERT ON high "
                  "FOR EACH ROW EXECUTE FUNCTION skip_row()")
            check("INSERT INTO items VALUES (1,'first') RETURNING 5,-17,a")
            check("INSERT INTO items VALUES (2,'skip'),(1,'after'),(2,'last') RETURNING 6,tableoid::regclass")
            check("INSERT INTO items VALUES (1,'fail'),(3,'bad') RETURNING 0","23514")
            check("WITH ins AS (INSERT INTO items VALUES(1,'keep'),(2,'skip') RETURNING 12) SELECT * FROM ins")
        check("INSERT INTO items VALUES(2,'ignored') RETURNING 8")
        check("SELECT * FROM items ORDER BY b")
        if restart:
            check("DROP TABLE items")
            check("DROP FUNCTION skip_row()")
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
            print(layout, len(actual), 'constant RETURNING observations matched PostgreSQL')
