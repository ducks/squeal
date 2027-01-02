"""Check expression statistics."""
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
            check("CREATE TABLE data(a int,b int,c text)")
            check("CREATE STATISTICS source ON (c || a) FROM data")
            check("ALTER TABLE data DROP COLUMN b")
            check("CREATE TABLE copied(n int, LIKE data INCLUDING ALL)")
            check("INSERT INTO copied VALUES(2,3,'a'),(1,3,'a'),(NULL,3,NULL)")
            check("ANALYZE copied")
            check("DROP TABLE data")
        check("SELECT stxname,stxkeys,stxkind,pg_get_statisticsobjdef_columns(oid),stxexprs IS NOT NULL FROM pg_statistic_ext WHERE stxrelid='copied'::regclass")
        if restart:
            check("ALTER TABLE copied DROP COLUMN c")
            check("SELECT stxname FROM pg_statistic_ext WHERE stxrelid='copied'::regclass")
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
            print(layout, len(actual), 'expression statistics observations matched PostgreSQL')
