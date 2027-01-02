"""Check LIKE B-tree indexes."""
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
            check("CREATE TABLE donor(k text,v int UNIQUE)")
            check("CREATE UNIQUE INDEX partial ON donor(k) WHERE k <> 'skip'")
            check("CREATE INDEX folded ON donor(lower(k))")
            check("CREATE TABLE child(n int,LIKE donor INCLUDING INDEXES)")
            check("DROP TABLE donor")
            check("INSERT INTO child VALUES (1,'skip',1),(2,'skip',2),(3,'x',3)")
        check("INSERT INTO child VALUES (4,'skip',2)", "23505")
        check("INSERT INTO child VALUES (4,'x',4)", "23505")
        check("SELECT indexname FROM pg_indexes WHERE tablename='child' ORDER BY indexname")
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
            print(layout, len(actual), 'LIKE B-tree observations matched PostgreSQL')
