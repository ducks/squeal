"""Compare membership and existence predicates and prepared execution with PostgreSQL."""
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
        check("SELECT 'int4in' IN (SELECT typinput FROM pg_type WHERE oid = 23)", "22P02")
        check("INSERT INTO items VALUES (1,'x'),(2,'y'),(3,'z'),(NULL,NULL)")
        check("CREATE VIEW selected AS SELECT k FROM choices WHERE k > 1")
        truth = """SELECT n, n IN (SELECT k FROM choices), n NOT IN (SELECT k FROM choices),
                   label IN (SELECT label FROM choices) FROM items ORDER BY n"""
        check(truth)
        existence = ("SELECT n, EXISTS (SELECT 1 FROM choices c WHERE c.k=i.n), "
                     "NOT EXISTS (SELECT 1 FROM choices c WHERE k=i.n AND c.label=i.label) "
                     "FROM items i ORDER BY n")
        check(existence)
        check("SELECT EXISTS (SELECT * FROM choices), NOT EXISTS (SELECT k,label FROM choices)")
        check("SELECT EXISTS (SELECT 1), EXISTS (SELECT NULL WHERE false), EXISTS (SELECT NULL)")
        check("SELECT EXISTS (SELECT count(*) FROM choices)")
        check("INSERT INTO choices VALUES (1,'y'),(1,'y'),(3,'z')")
        check(truth)
        check("INSERT INTO choices VALUES (NULL,NULL)")
        check(truth)
        check(existence)
        check("SELECT n, EXISTS (SELECT 1 FROM choices WHERE k=n), "
              "NOT EXISTS (SELECT 1 FROM choices c WHERE n=c.k AND c.label=i.label) "
              "FROM items i ORDER BY n")
        check("SELECT n FROM items WHERE NOT EXISTS (SELECT 1 FROM choices WHERE k=n "
              "AND label='z') ORDER BY n")
        check("SELECT n FROM items WHERE EXISTS (SELECT 1 FROM choices WHERE label=label) ORDER BY n")
        check("SELECT n FROM items WHERE EXISTS (SELECT 1 WHERE n=1)")
        check("SELECT n FROM items WHERE EXISTS (SELECT 1 FROM selected WHERE k=n) ORDER BY n")
        check("SELECT i.n FROM items i, items j WHERE EXISTS (SELECT 1 FROM choices WHERE k=n)", '42702')
        check("SELECT n FROM items WHERE EXISTS (SELECT 1 FROM choices WHERE k=missing)", '42703')
        check("CREATE TYPE shades AS ENUM ('red','blue')")
        check("SELECT * FROM pg_enum WHERE NOT EXISTS (SELECT 1 FROM pg_type WHERE pg_type.oid = enumtypid)")
        check("SELECT EXISTS (SELECT 1/0 FROM choices), EXISTS (SELECT 1 FROM choices LIMIT 0)")
        check("SELECT EXISTS (SELECT 1 FROM choices OFFSET 4), EXISTS (SELECT 1 FROM choices OFFSET 3)")
        check("SELECT n FROM items i WHERE NOT EXISTS (SELECT 1 FROM choices c "
              "WHERE i.n=k AND label=i.label AND k > 0 AND label IS NOT NULL) ORDER BY n")
        check("SELECT n FROM items i WHERE EXISTS (SELECT 1 FROM choices c "
              "WHERE k=i.n AND label=i.label AND (k=3 OR k=1)) ORDER BY n")
        check("SELECT n FROM items i WHERE EXISTS (SELECT * FROM selected c WHERE k=i.n)")
        check("SELECT n,EXISTS (SELECT 1 WHERE i.n = 1) FROM items i ORDER BY n")
        check("SELECT EXISTS (SELECT 1 WHERE NOT EXISTS (SELECT 1 WHERE false))")
        check("SELECT EXISTS (SELECT missing FROM choices)", '42703')
        check("SELECT EXISTS (SELECT 1 FROM missing)", '42P01')
        check("SELECT i.n FROM items i WHERE EXISTS (SELECT 1 FROM choices c WHERE c.k=i.label)", '42883')
        check("CREATE TABLE links (parent int, keys int[], enabled boolean, valid boolean)")
        check("INSERT INTO links VALUES (1,'[0:1]={1,2}',true,true),(2,'[0:1]={2,3}',true,NULL)")
        check("SELECT n FROM items i WHERE NOT EXISTS (SELECT 1 FROM links l "
              "WHERE parent=i.n AND keys[0]=i.n AND enabled AND valid) ORDER BY n")
        sql = ("SELECT n FROM items i WHERE EXISTS (SELECT 1 FROM choices c WHERE "
               "c.k=n AND c.k>$1::bigint) ORDER BY n")
        record('parse exists', client.named_parse(sql, 'existence'))
        record('describe exists', client.named_describe('existence'))
        for cutoff in [b'0', b'1', None]:
            record('bind exists', client.named_bind('existence', values=(cutoff,)))
            record('execute exists', client.named_execute())
            client.sync()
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
        check("CREATE VIEW v AS SELECT 1 IN (SELECT 1) AS ok")
        if native:
            for sql, code in [
                ("SELECT EXISTS (SELECT 1 FROM choices WHERE " + " AND ".join(["k=i.n"] * 33)
                 + ") FROM items i", '54000'),
                ("SELECT EXISTS (SELECT 1 FROM choices WHERE k=i.n OFFSET 1) FROM items i", '0A000'),
                ("SELECT EXISTS (SELECT 1 FROM choices WHERE k=n OFFSET 1) FROM items", '0A000'),
                ("SELECT EXISTS (SELECT 1 FROM choices WHERE " + " AND ".join(["k=n"] * 33)
                 + ") FROM items", '54000'),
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
        print(len(expected), 'IN and EXISTS subquery observations matched PostgreSQL')


if __name__ == '__main__':
    main()
