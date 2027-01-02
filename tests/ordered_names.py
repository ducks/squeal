"""Check ordered names."""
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
        check("SELECT array_agg(attname ORDER BY attnum DESC) FROM pg_attribute WHERE attrelid='data'::regclass AND attnum>0")
        check("SELECT s.stxname,array_agg(a.attname ORDER BY u.n) FROM pg_statistic_ext s CROSS JOIN LATERAL unnest(s.stxkeys::int2[]) WITH ORDINALITY AS u(num,n) JOIN pg_attribute a ON s.stxrelid=a.attrelid AND a.attnum=u.num GROUP BY s.stxname ORDER BY s.stxname")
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
            print(layout, len(actual), 'ordered names observations matched PostgreSQL')
