"""Compare statement trigger loops with PostgreSQL."""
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
            results.append((sql, rows(events), details, [e["fields"]["M"] for e in events if e["tag"] == "N"], [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(a int,b text)")
            check("CREATE FUNCTION show_items() RETURNS trigger LANGUAGE plpgsql AS $$ "
                  "DECLARE rec record; BEGIN FOR rec IN SELECT a,b FROM items ORDER BY a LOOP "
                  "RAISE NOTICE 'a %, b %',rec.a,rec.b; END LOOP; RETURN NEW; END $$")
            check("CREATE TRIGGER show_after AFTER INSERT ON items FOR EACH STATEMENT EXECUTE FUNCTION show_items()")
            check("INSERT INTO items VALUES(2,'two'),(1,'one')")
            check("BEGIN")
            check("INSERT INTO items VALUES(3,NULL)")
            check("ROLLBACK")
        check("SELECT * FROM items ORDER BY a")
        if restart:
            check("INSERT INTO items VALUES(4,'four')")
            check("DROP TABLE items")
            check("DROP FUNCTION show_items()")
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
            print(layout, len(actual), 'trigger loop observations matched PostgreSQL')
