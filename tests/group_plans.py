"""Check prepared grouping on PostgreSQL's simple query protocol."""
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

        check("CREATE TEMP TABLE products(id int PRIMARY KEY, label text, price numeric)")
        check("CREATE TEMP TABLE sales(id int, n int)")
        check("INSERT INTO products VALUES (1,'a',3.50),(2,'b',1.25)")
        check("INSERT INTO sales VALUES (1,3),(1,2)")
        check("SELECT id + 0, upper(p.label), sum(s.n)*p.price AS total FROM products p LEFT JOIN sales s USING(id) GROUP BY id ORDER BY id")
        check("PREPARE subtotals AS SELECT id + 0, upper(label) FROM products GROUP BY id ORDER BY id")
        check("EXECUTE subtotals")
        check("ALTER TABLE products DROP CONSTRAINT products_pkey")
        check("EXECUTE subtotals", "42803")
        check("ALTER TABLE products ADD PRIMARY KEY(id)")
        check("EXECUTE subtotals")
        check("DEALLOCATE subtotals")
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
        print(len(actual), 'prepared grouping checks matched PostgreSQL')
