"""Compare repeated VALUES CTE scans with the pinned PostgreSQL server."""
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
            results.append((sql, frames(events) if code is None else code))

        numeric = "WITH v(x) AS (VALUES('0'::numeric),('1'),('-1'),('4.2'),('inf'),('-inf'),('nan')) "
        scans = " FROM v AS v1(x1), v AS v2(x2)"
        check(numeric + "SELECT x1, x2, x1 + x2 AS sum, x1 - x2 AS diff, x1 * x2 AS prod" + scans)
        check(numeric + "SELECT x1, x2, x1 / x2 AS quot, x1 % x2 AS mod, div(x1, x2) AS div"
              + scans + " WHERE x2 != 0")
        check("WITH v(x) AS (VALUES('2'::numeric),('4.2'),('inf'),('nan')) "
              "SELECT x1, x2, log(x1, x2)" + scans)
        pairs = "WITH pairs(a,b) AS (VALUES (-1,'red'),(2,'blue'),(NULL,'cyan')) "
        check(pairs + "SELECT l.i,l.b,r.a,r.b FROM pairs l(i), pairs r ORDER BY l.i,r.a")
        check(pairs + "SELECT * FROM pairs p(x,y), pairs q(z,w) WHERE x < z")
        check(pairs + "SELECT p.a,q.a FROM pairs p LEFT JOIN pairs q ON p.a < q.a ORDER BY p.a")
        check(pairs + "SELECT a,p.b,q.b FROM pairs p JOIN pairs q USING (a) ORDER BY a")
        check(pairs + "SELECT p.a,q.a FROM pairs p, pairs q WHERE q.a >= 0")
        check(pairs + "SELECT p.a,q.a FROM pairs p, pairs q WHERE 0 > q.a")
        check(pairs + "SELECT count(*) FROM pairs p, pairs q, pairs r WHERE p.a = q.a")
        check(pairs + "SELECT a FROM pairs p, pairs q", "42702")
        check(pairs + "SELECT * FROM pairs p, pairs p", "42712")
        check(pairs + "SELECT * FROM pairs p(x,y,z), pairs q", "42P10")
    return results


def limits(port):
    with closing(Client(port)) as client:
        for body in ["random()", "lower('a')", "ROW(1, random())"]:
            sql = f"WITH t(x) AS (VALUES ({body})) SELECT * FROM t a,t b"
            assert error_code(query(client, sql)) == '0A000', sql
        sql = "WITH t(x) AS (VALUES (1)) SELECT (SELECT x FROM t) AS x FROM t a, t b"
        assert error_code(query(client, sql)) == "0A000"
        scans = ','.join(f't a{i}' for i in range(9))
        sql = f"WITH t(x) AS (VALUES (1)) SELECT * FROM {scans}"
        assert error_code(query(client, sql)) == '54000'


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
            limits(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'VALUES join checks matched PostgreSQL and Squeal limits passed')
