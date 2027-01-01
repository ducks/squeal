"""Compare redundant update suppression, changed rows and command counts."""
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
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE notes (id int primary key, payload text, live bool)")
            check("INSERT INTO notes VALUES (1,'old',TRUE),(2,NULL,FALSE),(3,'new',NULL)")
            check("CREATE TRIGGER skip_dupes BEFORE UPDATE ON notes FOR EACH ROW "
                  "EXECUTE PROCEDURE suppress_redundant_updates_trigger()")
            check("UPDATE notes SET payload=payload RETURNING id")
            check("UPDATE notes SET payload='new' WHERE id=1 RETURNING id")
            check("UPDATE notes SET payload=NULL WHERE id=2 RETURNING id")
            check("UPDATE notes SET payload='new' RETURNING id")
            check("UPDATE notes SET live=TRUE WHERE id=3 RETURNING id")
            check("UPDATE notes SET live=NULL WHERE id=3 RETURNING id")
            check("BEGIN")
            check("DROP TRIGGER skip_dupes ON notes")
            check("UPDATE notes SET live=live")
            check("ROLLBACK")
        check("SELECT * FROM notes ORDER BY id")
        check("UPDATE notes SET payload='new' RETURNING id")
        if restart:
            check("UPDATE notes SET payload=NULL RETURNING payload")
            check("UPDATE notes SET payload=NULL")
            check("DROP TRIGGER IF EXISTS skip_dupes ON notes")
            check("UPDATE notes SET payload=NULL")
            check("DROP TABLE notes")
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
            print(layout, len(actual), 'redundant update observations matched PostgreSQL')
