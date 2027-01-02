"""Compare row projections with PostgreSQL."""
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
            check("INSERT INTO links VALUES('a','x'),('b','y'),('c','x'),('d',NULL)")
            check("INSERT INTO tags VALUES('x','one'),('y','two'),(NULL,'none')")
            check("CREATE FUNCTION tagged(tags) RETURNS SETOF links AS 'select * from links where category=$1.label' LANGUAGE SQL")
        check("SELECT note(tagged(ROW('x','z'))) ORDER BY 1")
        check("SELECT *,note(tagged(t.*)) FROM tags t ORDER BY 1,3")
        check("SELECT (tagged(ROW('x','z'))).note ORDER BY 1")
        check("SELECT note(tagged(ROW(NULL,'z')))")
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
            print(layout, len(actual), 'row projection observations matched PostgreSQL')
