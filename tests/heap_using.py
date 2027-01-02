"""Check heap USING."""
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
            check("CREATE TABLE normal(a int) USING heap")
            check("INSERT INTO normal VALUES(7)")
            check("CREATE TABLE copied USING heap AS SELECT * FROM normal")
            check("CREATE TABLE root(x int) PARTITION BY list(x) USING heap")
            check("CREATE TABLE part PARTITION OF root FOR VALUES IN (1) USING heap")
            check("CREATE TABLE implicit_heap(x int) PARTITION BY list(x)")
            check("CREATE TABLE unknown_am(a int) USING no_such_am","42704")
            check("CREATE TABLE wrong_am(a int) USING btree","55000")
        check("SELECT * FROM copied")
        check("SELECT relname,relam FROM pg_class WHERE relname IN ('normal','root','part','implicit_heap','copied') ORDER BY relname")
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
            print(layout, len(actual), 'heap USING observations matched PostgreSQL')
