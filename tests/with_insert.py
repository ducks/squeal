"""Check read-only WITH sources feeding INSERT SELECT."""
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
            commands = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, commands, rows(events), details))

        if not restart:
            check("CREATE TABLE history (n int PRIMARY KEY, body text, copy text)")
            check("WITH pieces AS (SELECT string_agg(x::text,'-') AS result "
                  "FROM generate_series(1,30) s(x)) INSERT INTO history "
                  "SELECT 1,result,result FROM pieces RETURNING n, body")
            check("WITH s AS (SELECT x FROM generate_series(1,6) t(x)) "
                  "INSERT INTO history(n,body) SELECT src.x, src.x::text "
                  "FROM s AS src WHERE x>2 ORDER BY src.x DESC RETURNING n")
            check("WITH s AS (SELECT n FROM history) INSERT INTO history(n) "
                  "SELECT n+10 FROM s")
            check("WITH s AS (SELECT x FROM generate_series(1,9) t(x)) "
                  "INSERT INTO history(n) SELECT x FROM s ORDER BY x DESC", "23505")
            check("BEGIN")
            check("WITH s AS (SELECT 55 AS i) INSERT INTO history(n) SELECT i FROM s")
            check("ROLLBACK")
        check("SELECT n, body, copy FROM history ORDER BY n")
        if restart:
            check("WITH live AS (SELECT n,body FROM history) "
                  "INSERT INTO history(n,copy) SELECT n+50,body FROM live WHERE n<=3")
            check("SELECT n,body,copy FROM history ORDER BY n")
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
            print(layout, len(actual), 'WITH INSERT observations matched PostgreSQL')
