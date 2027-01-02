"""Compare adopted index creation and relation identity through restart."""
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
            check("CREATE TABLE samples(a int,b int)")
            check("INSERT INTO samples VALUES (1,2)")
            for key, kind in [("a","PRIMARY KEY"),("b","UNIQUE")]:
                old, new = "temp_" + key, "named_" + key
                check(f"CREATE UNIQUE INDEX {old} ON samples({key})")
                check("BEGIN")
                check(f"ALTER TABLE samples ADD CONSTRAINT {new} {kind} USING INDEX {old}")
                check("ROLLBACK")
                probe = lambda index: rows(query(client, f"SELECT oid FROM pg_class WHERE relname='{index}'"))
                before = probe(old)
                check(f"ALTER TABLE samples ADD CONSTRAINT {new} {kind} USING INDEX {old}")
                assert before and before == probe(new) and not probe(old)
        for label in ["named_a", "named_b"]:
            check(f"SELECT pg_get_indexdef('{label}'::regclass)")
        check("INSERT INTO samples VALUES (1,3)", "23505")
        check("INSERT INTO samples VALUES (3,2)", "23505")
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
            print(layout, len(actual), 'adopted index observations matched PostgreSQL')
