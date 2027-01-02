"""Compare named row parameterss with PostgreSQL."""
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
            check("CREATE FUNCTION short_name(category tags) RETURNS SETOF links AS 'select * from links where category=category.label' LANGUAGE SQL")
            check("CREATE FUNCTION long_name(category tags) RETURNS SETOF links AS 'select * from links where links.category=long_name.category.label' LANGUAGE SQL")
            check("CREATE FUNCTION shadow(category text) RETURNS SETOF links AS 'select * from links where links.category=category' LANGUAGE SQL")
        check("SELECT * FROM short_name(ROW('x','z')) ORDER BY 1")
        check("SELECT * FROM long_name(ROW('x','z')) ORDER BY 1")
        check("BEGIN")
        check("INSERT INTO links VALUES('e','y')")
        check("SELECT note(shadow('x')) ORDER BY 1")
        check("ROLLBACK")
        check("SELECT note(shadow('x')) ORDER BY 1")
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
            print(layout, len(actual), 'named row parameters observations matched PostgreSQL')
