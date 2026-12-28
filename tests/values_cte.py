"""Compare values cte with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            client.send('Q', sql.encode() + bytes(1))
            events = []
            while not events or events[-1]['tag'] != 'Z':
                events.extend(client.read_until({'D', 'Z'}))
            record(sql, events, code)

        check("WITH v(a,b) AS (VALUES (1,'two'),(3,'four')) SELECT a,b FROM v ORDER BY a DESC")
        check("WITH v(n) AS (VALUES (x'3f800000'),(x'40000000')) "
              "SELECT i FROM (SELECT n::integer AS i FROM v OFFSET 0) t")
        data = ','.join(f"(x'{i:08x}')" for i in range(300))
        check(f"WITH v(bits) AS (VALUES {data}) "
              "SELECT float4send(f), f, f::text::real, float4send(f::text::real) = float4send(f) AS ok "
              "FROM (SELECT bits::integer::real AS f FROM v OFFSET 0) t")
        check("WITH vals(a) AS (VALUES (NULL),(4),(3)) SELECT x.a FROM vals x ORDER BY a")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'values cte observations matched PostgreSQL')


if __name__ == '__main__':
    main()
