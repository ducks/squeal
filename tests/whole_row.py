"""Check whole rows and RETURNING expressions on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((code, events[-1]['status']))
            else:
                results.append(frames(events))

        check("CREATE TABLE samples(k integer, t text, extra int)")
        check("INSERT INTO samples VALUES (2, 'foo,bar', NULL), (3, 'a b', 5)")
        check("SELECT s::text AS contents FROM samples s ORDER BY k")
        check("UPDATE samples SET t = 'next' WHERE k = 2 RETURNING samples::text AS contents")
        check("UPDATE samples SET k = k + 1 WHERE k = 3 RETURNING k + 2 AS n, upper(t) AS label")
        check("UPDATE samples SET k = 5 RETURNING 1 / (k-5) AS quotient", "22012")
        check("SELECT samples::text AS contents FROM samples ORDER BY k")
        check("DELETE FROM samples AS v WHERE k = 4 RETURNING v::text AS removed")
        check("SELECT s::text AS item FROM samples s")
        check("CREATE TABLE same_name(same_name int)")
        check("INSERT INTO same_name VALUES(42)")
        check("SELECT same_name + 1 AS n FROM same_name")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'whole-row checks matched PostgreSQL')
