"""Compare nested row functions with PostgreSQL."""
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
            check("CREATE TABLE tags (label text, detail text)")
            check("CREATE TABLE links (note text, category text)")
            check("CREATE TABLE notes (title text, ref text)")
            check("INSERT INTO links VALUES('a','x'),('b','y'),('c','x')")
            check("INSERT INTO tags VALUES('x','one'),('y','two'),(NULL,'none')")
            check("INSERT INTO notes VALUES('a1','a'),('a2','a'),('b1','b')")
            check("CREATE FUNCTION tagged(tags) RETURNS SETOF links AS 'select * from links where category=$1.label' LANGUAGE SQL")
            check("CREATE FUNCTION details(links) RETURNS SETOF notes AS 'select * from notes where ref=$1.note' LANGUAGE SQL")
        check("SELECT label,note(t.tagged),title(details(t.tagged)) FROM tags t ORDER BY 1,2,3")
        check("SELECT (t.tagged).details.title,note(t.tagged),label FROM tags t ORDER BY 1,2,3")
        check("SELECT title(details(t.tagged)),t.*,note(t.tagged) FROM tags t ORDER BY 1")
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
            print(layout, len(actual), 'nested row function observations matched PostgreSQL')
