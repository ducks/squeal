"""Compare UPDATE transition tables with PostgreSQL."""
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

        update = " ON CONFLICT(a) DO UPDATE SET b=excluded.b"
        if not restart:
            check("CREATE TABLE items(a int UNIQUE,b text) PARTITION BY LIST(a)")
            check("CREATE TABLE low PARTITION OF items FOR VALUES IN (1)")
            check("CREATE TABLE high(b text,a int UNIQUE)")
            check("ALTER TABLE items ATTACH PARTITION high FOR VALUES IN (2,3)")
            check("CREATE TABLE plain(a int UNIQUE,b text)")
            check("CREATE FUNCTION changes() RETURNS trigger LANGUAGE plpgsql AS $$ "
                  "DECLARE x record; BEGIN FOR x IN SELECT * FROM changed LOOP "
                  "RAISE NOTICE 'id % and value %',x.a,x.b; END LOOP; RETURN NEW; END $$")
            for table in ('items','plain'):
                check(f"CREATE TRIGGER changed_rows AFTER UPDATE ON {table} "
                      "REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION changes()")
                check(f"INSERT INTO {table} VALUES(1,'one'),(2,'two')")
                check(f"INSERT INTO {table} VALUES(2,'dos'),(1,'uno'),(3,'new')" + update)
                check(f"INSERT INTO {table} VALUES(2,'skip')" + update + " WHERE excluded.a=3")
                check(f"INSERT INTO {table} VALUES(3,'three')" + update + " RETURNING *")
            check("UPDATE plain SET b='updated' WHERE a=1")
            check("CREATE FUNCTION stop_update() RETURNS trigger LANGUAGE plpgsql AS $$ "
                  "DECLARE changed_row record; BEGIN FOR changed_row IN SELECT * FROM changed LOOP "
                  "RAISE EXCEPTION 'rejected'; END LOOP; RETURN NULL; END $$")
            check("CREATE TRIGGER abort_update AFTER UPDATE ON items "
                  "REFERENCING NEW TABLE AS changed FOR EACH STATEMENT EXECUTE FUNCTION stop_update()")
            check("INSERT INTO items VALUES(1,'failed')" + update, "P0001")
            check("DROP TRIGGER abort_update ON items")
            check("DROP FUNCTION stop_update()")
            check("BEGIN")
            check("INSERT INTO items VALUES(1,'rolled')" + update)
            check("ROLLBACK")
        check("SELECT * FROM items ORDER BY a")
        if restart:
            check("INSERT INTO items VALUES(2,'again')" + update)
            check("DROP TABLE items,plain")
            check("DROP FUNCTION changes()")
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
            print(layout, len(actual), 'UPDATE transition observations matched PostgreSQL')
