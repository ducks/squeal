"""Compare one-column membership predicates and prepared execution with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE items (n int, label text)")
        check("CREATE TABLE choices (k bigint, label varchar)")
        check("INSERT INTO items VALUES (1,'x'),(2,'y'),(3,'z'),(NULL,NULL)")
        check("CREATE VIEW selected AS SELECT k FROM choices WHERE k > 1")
        truth = """SELECT n, n IN (SELECT k FROM choices), n NOT IN (SELECT k FROM choices),
                   label IN (SELECT label FROM choices) FROM items ORDER BY n"""
        check(truth)
        check("INSERT INTO choices VALUES (1,'y'),(1,'y'),(3,'z')")
        check(truth)
        check("INSERT INTO choices VALUES (NULL,NULL)")
        check(truth)
        check("SELECT NULL IN (SELECT 1 WHERE false), NULL NOT IN (SELECT 1 WHERE false)")
        check("SELECT 1 IN (SELECT 1), 'x' IN (SELECT 'x'), 1 NOT IN (SELECT NULL::int)")
        check("SELECT 1::smallint IN (SELECT 32769), 2147483648::bigint IN (SELECT 1)")
        check("SELECT n FROM items WHERE n IN (SELECT k FROM selected) ORDER BY n")
        check("SELECT n FROM items WHERE n IN (SELECT k FROM choices ORDER BY k LIMIT 1 OFFSET 1)")
        check("SELECT n FROM items WHERE n NOT IN (SELECT k FROM choices WHERE k IS NOT NULL "
              "UNION SELECT n FROM items WHERE label IN (SELECT label FROM choices)) ORDER BY n")
        check("SELECT n FROM items WHERE n IN (SELECT k FROM choices WHERE k IN "
              "(SELECT n FROM items WHERE n NOT IN (SELECT 1))) ORDER BY n")
        check("SELECT n FROM items WHERE n IN (SELECT k FROM choices) UNION "
              "SELECT n FROM items WHERE n IN (SELECT 2) ORDER BY 1")
        check("SELECT SUM(n) FROM items WHERE n IN (SELECT k FROM choices)")
        check("SELECT n FROM items WHERE n IN (SELECT SUM(n) FROM items WHERE false)")
        check("SELECT n FROM items WHERE n IN (SELECT k, label FROM choices)", '42601')
        check("SELECT n FROM items WHERE n IN (SELECT label FROM choices)", '42883')
        check("SELECT n FROM items WHERE n IN (SELECT missing FROM choices)", '42703')
        check("SELECT n FROM items WHERE n IN (SELECT k FROM absent)", '42P01')
        check("SELECT n FROM items WHERE n IN (SELECT k FROM choices WHERE false) LIMIT 0")
        sql = """SELECT n FROM items WHERE n IN
                 (SELECT k FROM choices WHERE k > $1 UNION ALL SELECT $2::bigint) ORDER BY n"""
        record('parse', client.named_parse(sql, 'membership'))
        record('describe', client.named_describe('membership'))
        for values in [(b'1', b'2'), (b'3', b'1'), (None, None)]:
            record('bind', client.named_bind('membership', values=values))
            record('execute', client.named_execute())
            client.sync()
        if native:
            for sql, code in [
                ("CREATE VIEW v AS SELECT 1 IN (SELECT 1) AS ok", '0A000'),
                ("SELECT n FROM items WHERE n IN (SELECT items.n)", '42P01'),
                ("SELECT " + "1 IN (SELECT " * 7 + "1" + ")" * 7, '54000'),
                ("SELECT " + ",".join(["1 IN (SELECT 1)"] * 17), '54000'),
            ]:
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-in-subqueries-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port, True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'IN subquery observations matched PostgreSQL')


if __name__ == '__main__':
    main()
