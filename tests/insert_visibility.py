"""Compare role-scoped INSERT diagnostics with PostgreSQL."""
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
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        write = ("WITH ins AS (INSERT INTO src VALUES(1,'oops') RETURNING 1) "
                 "INSERT INTO dst(k) SELECT * FROM ins")
        if not restart:
            check("CREATE TABLE src(a int,b text) PARTITION BY LIST(a)")
            check("CREATE TABLE child PARTITION OF src FOR VALUES IN(1)")
            check("CREATE TABLE other PARTITION OF src FOR VALUES IN(3)")
            check("CREATE FUNCTION jump() RETURNS trigger LANGUAGE plpgsql "
                  "AS $$BEGIN NEW.a=2; RETURN NEW; END$$")
            check("CREATE TRIGGER jump_insert BEFORE INSERT ON child FOR EACH ROW EXECUTE FUNCTION jump()")
            check("CREATE TABLE dst(label text DEFAULT 'hidden',k int NOT NULL CHECK(k>0))")
            check("CREATE ROLE limited")
            check("GRANT INSERT ON src TO limited")
            check("SET ROLE limited")
            check(write, "42501")
            check("RESET ROLE")
            check("GRANT INSERT ON dst TO limited")
            check("SET ROLE limited")
            check(write, "23514")
            check("INSERT INTO dst(k) VALUES (0)", "23514")
            check("INSERT INTO dst(k) VALUES (NULL)", "23502")
            check("WITH ins AS (INSERT INTO src VALUES(3,'ok') RETURNING 6) "
                  "INSERT INTO dst(k) SELECT * FROM ins")
            check("RESET ROLE")
            check("GRANT SELECT(label) ON dst TO limited")
        check("SET ROLE limited")
        check(write, "23514")
        check("INSERT INTO dst(k) VALUES (0)", "23514")
        check("RESET ROLE")
        check("SELECT * FROM src")
        check("SELECT * FROM dst")
        if restart:
            check("DROP TABLE src,dst")
            check("DROP FUNCTION jump()")
            check("DROP ROLE limited")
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
            print(layout, len(actual), 'role-scoped INSERT observations matched PostgreSQL')
