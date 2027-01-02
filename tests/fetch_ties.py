"""Compare ordered FETCHs with PostgreSQL."""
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
        for tail in ("FETCH FIRST ROW WITH TIES","FETCH NEXT 0 ROWS WITH TIES",
                     "OFFSET 1 ROW FETCH FIRST 1 ROW WITH TIES","FETCH FIRST 2 ROWS WITH TIES OFFSET 1",
                     "FETCH FIRST NULL ROWS ONLY", "FETCH NEXT (1+1) ROWS ONLY"):
            check("SELECT k FROM peers ORDER BY k " + tail)
        check("SELECT k,j FROM peers ORDER BY k,j FETCH FIRST 2 ROWS WITH TIES")
        check("SELECT k FROM peers ORDER BY k DESC FETCH NEXT ROWS WITH TIES")
        check("SELECT k FROM peers UNION ALL SELECT k FROM peers ORDER BY 1 FETCH FIRST 1 ROW WITH TIES")
        check("SELECT k FROM peers FETCH FIRST 2 ROWS WITH TIES","42601")
        check("SELECT k FROM peers ORDER BY k FETCH FIRST NULL ROW WITH TIES","2201W")
        check("SELECT k FROM peers ORDER BY k FETCH FIRST ROW WITH TIES FOR UPDATE SKIP LOCKED","42601")
        check("BEGIN")
        check("DECLARE c CURSOR FOR SELECT k FROM peers ORDER BY k FETCH FIRST 2 ROWS WITH TIES")
        check("FETCH ALL IN c")
        check("FETCH BACKWARD ALL IN c")
        check("ROLLBACK")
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
            print(layout, len(actual), 'ordered FETCH observations matched PostgreSQL')
