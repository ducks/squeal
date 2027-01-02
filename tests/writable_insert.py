"""Compare writable WITH INSERT consumers with PostgreSQL."""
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
            check("CREATE TABLE src(a int NOT NULL,b text)")
            check("CREATE TABLE dst(label text DEFAULT 'fallback',k int NOT NULL CHECK(k>0))")
            check("WITH ins AS (INSERT INTO src VALUES(1,'one'),(2,'two') RETURNING 5) "
                  "INSERT INTO dst(k) SELECT * FROM ins RETURNING *")
            check("WITH ins(i,t) AS (INSERT INTO src VALUES(3,'three') RETURNING *) "
                  "INSERT INTO dst SELECT t,i FROM ins RETURNING *")
            check("WITH ins AS (INSERT INTO src VALUES(4,'four') RETURNING a) "
                  "INSERT INTO dst(k) SELECT a FROM ins WHERE a<1")
            check("WITH ins AS (INSERT INTO src VALUES(5,'bad') RETURNING a) "
                  "INSERT INTO dst(k) SELECT 1/(a-5) FROM ins", "22012")
            check("WITH ins AS (INSERT INTO src VALUES(6,'bad') RETURNING -2) "
                  "INSERT INTO dst(k) SELECT * FROM ins", "23514")
            check("WITH ins AS (INSERT INTO src VALUES(NULL,'bad') RETURNING 2) "
                  "INSERT INTO dst(k) SELECT * FROM ins", "23502")
            check("BEGIN")
            check("WITH ins AS (INSERT INTO src VALUES(7,'rolled') RETURNING a) "
                  "INSERT INTO dst(k) SELECT a FROM ins")
            check("ROLLBACK")
        check("SELECT * FROM src ORDER BY a")
        check("SELECT * FROM dst ORDER BY k")
        if restart:
            check("DROP TABLE src,dst")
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
            print(layout, len(actual), 'writable WITH INSERT observations matched PostgreSQL')
