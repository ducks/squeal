"""Check nested hash."""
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
            check("CREATE TABLE tree(a int,b int) PARTITION BY HASH(a)")
            check("CREATE TABLE direct PARTITION OF tree FOR VALUES WITH (MODULUS 2,REMAINDER 0)")
            check("CREATE TABLE branch PARTITION OF tree FOR VALUES WITH (MODULUS 2,REMAINDER 1) PARTITION BY HASH(b)")
            check("CREATE TABLE even_leaf PARTITION OF branch FOR VALUES WITH (MODULUS 2,REMAINDER 0)")
            check("CREATE TABLE odd_leaf PARTITION OF branch FOR VALUES WITH (MODULUS 2,REMAINDER 1)")
            check("INSERT INTO tree VALUES (1,1),(1,2),(2,3),(3,4),(4,1),(5,2),(6,3),(7,4),(8,1),(NULL,NULL)")
        check("SELECT * FROM tree ORDER BY a,b")
        check("SELECT * FROM branch ORDER BY a,b")
        check("SELECT * FROM even_leaf ORDER BY a,b")
        check("SELECT * FROM odd_leaf ORDER BY a,b")
        check("INSERT INTO even_leaf VALUES(NULL,NULL)","23514")
        check("SELECT * FROM direct ORDER BY a,b")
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
            print(layout, len(actual), 'nested hash observations matched PostgreSQL')
