"""Exercise name predicates through conditional uniqueness and updates."""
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
            check("CREATE TABLE labels (id int, tag name)")
            check("INSERT INTO labels VALUES (1,'A'),(1,'C'),(1,NULL),(2,'J0')")
            check("CREATE INDEX tag_filter ON labels USING btree(tag name_ops) "
                  "WHERE labels.tag >= 'J' AND labels.tag < 'K'")
            check("CREATE UNIQUE INDEX early ON labels (id) WHERE tag < 'B'")
            check("CREATE UNIQUE INDEX middle ON labels (id) WHERE labels.tag >= 'J' AND labels.tag < 'K'")
        check("INSERT INTO labels VALUES (1,'AA')", "23505")
        check("INSERT INTO labels VALUES (2,'J9')", "23505")
        check("BEGIN")
        check("INSERT INTO labels VALUES (1,'B'),(1,NULL),(2,'K')")
        check("UPDATE labels SET tag='J8' WHERE tag='K'", "23505")
        check("ROLLBACK")
        check("SELECT id, tag FROM labels ORDER BY id, tag")
        if restart:
            check("UPDATE labels SET tag='Y' WHERE tag='J0'")
            check("INSERT INTO labels VALUES (2,'J9')")
            check("SELECT id, tag FROM labels ORDER BY id, tag")
            check("DROP TABLE labels")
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
            print(layout, len(actual), 'name predicate observations matched PostgreSQL')
