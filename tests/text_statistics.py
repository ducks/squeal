"""Check text statistics."""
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
            check("CREATE TABLE data(a varchar,b int,c text)")
            check("INSERT INTO data VALUES('x',2,'a'),('x',2,'b'),('y',3,'b'),(NULL,3,'b')")
            check("CREATE STATISTICS default_keys ON a,b FROM data")
            check("CREATE STATISTICS common_keys (mcv) ON b,c FROM data")
            check("ANALYZE data")
        check("SELECT stxname,stxkeys,stxkind FROM pg_statistic_ext WHERE stxrelid='data'::regclass ORDER BY stxname")
        if restart:
            check("DROP STATISTICS default_keys")
            check("SELECT stxname FROM pg_statistic_ext WHERE stxrelid='data'::regclass")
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
            print(layout, len(actual), 'text statistics observations matched PostgreSQL')
