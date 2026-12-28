"""Compare ordered and distinct aggregates with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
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
            record(sql, query(client, sql), code)

        check("CREATE TABLE items (id int, k uuid, g int)")
        check("SELECT count(DISTINCT k), array_agg(id ORDER BY k) FROM items")
        check("INSERT INTO items VALUES (2,'22222222-2222-2222-2222-222222222222',1),"
              "(1,'11111111-1111-1111-1111-111111111111',1),(3,NULL,2),(4,NULL,2),"
              "(NULL,'11111111-1111-1111-1111-111111111111',1)")
        check("SELECT count(DISTINCT k), count(DISTINCT g), count(k), count(*) FROM items")
        check("SELECT array_agg(id ORDER BY k), array_agg(k ORDER BY id) FROM items")
        check("SELECT array_agg(id ORDER BY id DESC),array_agg(id ORDER BY id ASC NULLS FIRST) FROM items")
        check("SELECT g, count(DISTINCT k),array_agg(id ORDER BY id DESC NULLS LAST) "
              "FROM items GROUP BY g ORDER BY g")
        check("SELECT array_agg(id) FROM (SELECT id FROM items ORDER BY id) sorted")
        check("SELECT count(DISTINCT id),array_agg(k ORDER BY id) FROM items WHERE g=2")
        check("SELECT count(DISTINCT i%10) FROM generate_series(1,200) i")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-ordered-aggregates-') as temp:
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
        print(len(expected), 'ordered aggregate observations matched PostgreSQL')


if __name__ == '__main__':
    main()
