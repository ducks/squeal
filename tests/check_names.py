"""Compare generated CHECK names, collision handling and array cardinalities."""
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
            results.append((sql, rows(events), details))

        if not restart:
            check("SELECT cardinality('{}'::int[]), cardinality(NULL::text[]), "
                  "cardinality(ARRAY[[1,2],[3,NULL]])")
            check("CREATE TABLE bounds (a int, b int, CHECK (a>0), CHECK (a<4), "
                  "CHECK (a<=b), CHECK (b<20 OR a=b))")
            check("INSERT INTO bounds VALUES (0,1)", "23514")
            check("INSERT INTO bounds VALUES (5,5)", "23514")
            check("INSERT INTO bounds VALUES (3,1)", "23514")
            check("INSERT INTO bounds VALUES (1,20)", "23514")
            check("INSERT INTO bounds VALUES (1,4)")
            check("ALTER TABLE bounds ADD CHECK (b < 2)", "23514")
            check("ALTER TABLE bounds ADD CHECK (b <> 15)")
            check("INSERT INTO bounds VALUES (2,15)", "23514")
            check("CREATE TABLE fixed (n int, CHECK (false))")
            check("INSERT INTO fixed VALUES(3)", "23514")
            check("CREATE TABLE items (words text[], codes int[], keys text[], "
                  "CHECK (cardinality(words)=cardinality(codes)), "
                  "CHECK (cardinality(words)=cardinality(keys)))")
            check("INSERT INTO items VALUES ('{one,two}', '{1,2}', '{a,b}'), "
                  "('{}','{}','{}'), (NULL, '{0}',NULL)")
            check("INSERT INTO items VALUES ('{x}', '{}', '{p}')", '23514')
            check("INSERT INTO items VALUES ('{x}', '{1}', '{}')", '23514')
            check("BEGIN")
            check("INSERT INTO items VALUES ('{x}','{1}','{x}')")
            check("ROLLBACK")
        check("SELECT * FROM bounds")
        check("SELECT count(*) FROM items")
        if restart:
            check("UPDATE items SET codes='{}'", "23514")
            check("SELECT cardinality(words), cardinality(codes), cardinality(keys) FROM items")
            check("INSERT INTO bounds VALUES(1,20)", "23514")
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
            print(layout, len(actual), 'CHECK name observations matched PostgreSQL')
