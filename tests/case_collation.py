"""Check case collation."""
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
            check("CREATE TABLE words(flag bool, a text, b text)")
            check("INSERT INTO words VALUES(true,'z','a'),(false,'y','Q'),(true,'é',NULL)")
        check('SELECT CASE WHEN o.flag THEN (SELECT i.b FROM words i WHERE i.a=o.a) ELSE o.a END COLLATE "C" AS chosen FROM words o ORDER BY 1')
        check('SELECT CASE WHEN flag THEN a ELSE b END COLLATE "C" AS item FROM words ORDER BY 1')
        check('SELECT CASE WHEN flag THEN 1 ELSE 2 END COLLATE "C" FROM words','42804')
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
            print(layout, len(actual), 'case collation observations matched PostgreSQL')
