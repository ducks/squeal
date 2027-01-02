"""Compare FETCH views with PostgreSQL."""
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
            check("CREATE TABLE peers(k int, j int)")
            check("INSERT INTO peers VALUES (1,1),(1,2),(1,2),(2,2),(2,3),(3,4),(NULL,5),(NULL,6)")
            for name, tail in (("tied","FETCH FIRST 1 ROW WITH TIES OFFSET 1"),
                               ("bounded","OFFSET 1 FETCH FIRST 1 ROW ONLY"),
                               ("nullable","FETCH FIRST (NULL+1) ROWS WITH TIES"),
                               ("converted","FETCH FIRST (2::bigint) ROWS WITH TIES"),
                               ("unbounded","FETCH FIRST NULL ROWS ONLY")):
                check(f"CREATE VIEW {name} AS SELECT k FROM peers WHERE k < 4 ORDER BY k {tail}")
        for name in ("tied","bounded","nullable","converted","unbounded"):
            check(f"SELECT pg_get_viewdef('{name}',true)")
            check(f"SELECT * FROM {name}")
            if restart:
                check(f"DROP VIEW {name}")
        if restart:
            check("DROP TABLE peers")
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
            print(layout, len(actual), 'FETCH view observations matched PostgreSQL')
