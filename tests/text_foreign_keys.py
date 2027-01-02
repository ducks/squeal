"""Check text foreign keys."""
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
            check("CREATE TABLE pk(k text PRIMARY KEY)")
            check("CREATE TABLE tree(parent text REFERENCES tree, LIKE pk INCLUDING INDEXES)")
            check("INSERT INTO tree VALUES ('A','B'),(NULL,'A'),('B','C')")
            check("INSERT INTO tree VALUES ('a','bad')","23503")
            check("CREATE TABLE child(k text REFERENCES pk)")
            check("INSERT INTO pk VALUES ('x')")
            check("INSERT INTO child VALUES ('x'),(NULL)")
        check("SELECT * FROM tree ORDER BY k")
        check("DELETE FROM tree WHERE k='A'","23503")
        check("DELETE FROM pk","23503")
        check("INSERT INTO child VALUES ('y')","23503")
        check("SELECT conname,conpfeqop FROM pg_constraint WHERE conrelid='tree'::regclass AND contype='f'")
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
            print(layout, len(actual), 'text foreign key observations matched PostgreSQL')
