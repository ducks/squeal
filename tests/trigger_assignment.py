"""Compare BEFORE INSERT field assignments with PostgreSQL."""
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

        def trigger(table, name, body):
            check(f"CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS "
                  f"$$ BEGIN {body} RETURN NEW; END; $$")
            check(f"CREATE TRIGGER {name} BEFORE INSERT ON {table} "
                  f"FOR EACH ROW EXECUTE PROCEDURE {name}()")

        scan = "SELECT tableoid::regclass,* FROM root ORDER BY a,b"
        if not restart:
            check("CREATE TABLE plain(a int,b int NOT NULL,c text)")
            trigger('plain', 'first_step', "NEW.b := NEW.a; NEW.c = 'first';")
            trigger('plain', 'second_step', "IF NEW.b = 2 THEN RETURN NULL; END IF; "
                    "IF NEW.c = 'first' THEN NEW.c := 'second'; END IF;")
            check("INSERT INTO plain VALUES (1),(2),(3) RETURNING *")
            check("INSERT INTO plain VALUES (4),(NULL)","23502")
            check("CREATE TABLE root (a int,b int) PARTITION BY RANGE(a,b)")
            check("CREATE TABLE branch (b int,a int) PARTITION BY RANGE ((b+0))")
            check("CREATE TABLE tip PARTITION OF branch FOR VALUES FROM (1) TO (7)")
            check("ALTER TABLE root ATTACH PARTITION branch FOR VALUES FROM (1,1) TO (1,10)")
            check("ALTER TABLE root ADD CONSTRAINT valid_b CHECK (b=3)")
            trigger('tip','bump', "IF NEW.b = 2 THEN NEW.b := 4; END IF;")
            check("INSERT INTO root VALUES (1,3),(1,2)", "23514")
            check("INSERT INTO branch VALUES (2,1)", "23514")
            check("INSERT INTO tip VALUES (2,1)", "23514")
            check(scan)
            check("ALTER TABLE root DROP CONSTRAINT valid_b")
            check("INSERT INTO root VALUES (1,2)")
            check("CREATE TABLE events (c text,a int,b int) PARTITION BY LIST(c)")
            check("CREATE TABLE bin (a int,c text,b int)")
            check("ALTER TABLE events ATTACH PARTITION bin FOR VALUES IN ('a')")
            trigger('bin','move', "NEW.c = 'b';")
            check("INSERT INTO events VALUES ('a',1,40)", "23514")
            check("INSERT INTO bin VALUES (1,'a',40)", "23514")
        check(scan)
        check("SELECT * FROM plain ORDER BY a")
        check("SELECT * FROM events")
        if restart:
            check("INSERT INTO events VALUES ('a',2,41)", "23514")
            check("INSERT INTO root VALUES (1,2)")
            check("INSERT INTO plain VALUES (5) RETURNING *")
            check(scan)
            check("DROP TABLE root,plain,events")
            check("DROP FUNCTION bump()")
            check("DROP FUNCTION move()")
            check("DROP FUNCTION first_step()")
            check("DROP FUNCTION second_step()")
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
            print(layout, len(actual), 'trigger assignment observations matched PostgreSQL')
