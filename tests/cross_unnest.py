"""Check cross unnest."""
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
            check("CREATE TABLE data(a int,b int,c int)")
            check("CREATE STATISTICS keys ON a,c FROM data")
            check("CREATE STATISTICS others ON a,b FROM data")
            check("CREATE TABLE input(key int,vals integer[])")
            check("INSERT INTO input VALUES (1,ARRAY[4,5]),(2,NULL),(3,ARRAY[6,7])")
        check("SELECT i.key,u.v,u.n FROM input i CROSS JOIN LATERAL unnest(i.vals) WITH ORDINALITY AS u(v,n) ORDER BY i.key,u.n")
        check("SELECT s.stxname,u.num,u.n FROM pg_statistic_ext s CROSS JOIN LATERAL unnest(s.stxkeys::int2[]) WITH ORDINALITY AS u(num,n) ORDER BY s.stxname,u.n")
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
            print(layout, len(actual), 'cross unnest observations matched PostgreSQL')
