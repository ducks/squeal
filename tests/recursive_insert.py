"""Recursive INSERT actions fail before any row changes."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '42P17'], notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE audit_items (id int, note text)")
            check("CREATE RULE bad AS ON INSERT TO audit_items DO INSTEAD "
                  "INSERT INTO audit_items VALUES (NEW.missing, NEW.note)", '42703')
            check("CREATE RULE loopback AS ON INSERT TO audit_items DO INSTEAD "
                  "INSERT INTO audit_items VALUES (NEW.id + 1, NEW.note || NEW.id::text)")
        check("INSERT INTO audit_items VALUES (2, 'a')", '42P17')
        check("INSERT INTO audit_items SELECT 2, 'b'", '42P17')
        check("SELECT * FROM audit_items")
        check("BEGIN")
        check("DROP RULE loopback ON audit_items")
        check("INSERT INTO audit_items VALUES (1, 'c')")
        check("ROLLBACK")
        check("INSERT INTO audit_items VALUES (1, NULL)", '42P17')
        if restart:
            check("DROP RULE IF EXISTS loopback ON audit_items")
            check("INSERT INTO audit_items VALUES (1, 'd') RETURNING *")
            check("DROP TABLE audit_items")
    return records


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
            print(layout, len(actual), 'recursive rule observations matched PostgreSQL')
