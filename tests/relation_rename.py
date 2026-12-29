"""Compare relation DDL diagnostics, dependency identities and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E']
            results.append((sql, fields, rows(events), errors))

        if not restart:
            setup = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/test_setup.sql'
            script = setup.read_text()
            for name in ('person', 'emp', 'student', 'stud_emp'):
                start = script.index(f'CREATE TABLE {name} (')
                check(script[start:script.index(';', start) + 1])
            check("ALTER TABLE nonesuch RENAME TO newnonesuch", "42P01")
            check("ALTER TABLE nonesuch RENAME TO stud_emp", "42P01")
            check("ALTER TABLE stud_emp RENAME TO student", "42P07")
            check("ALTER TABLE stud_emp RENAME TO stud_emp", "42P07")
            check("ALTER TABLE nonesuchrel RENAME COLUMN nonesuchatt TO newnonesuchatt", "42P01")
            check("CREATE VIEW pay_view AS SELECT salary FROM emp")
            check("ALTER TABLE emp RENAME COLUMN nonesuchatt TO newnonesuchatt", "42703")
            check("ALTER TABLE emp RENAME COLUMN salary TO manager", "42701")
            check("ALTER TABLE emp RENAME COLUMN salary TO ctid", "42701")
            check("DROP VIEW pay_view")
            check("DROP INDEX nonesuch", "42704")
            check("DROP INDEX public.nonesuch", "42704")
            check("SET search_path = ''")
            check("DROP INDEX nonesuch", "42704")
            check("SET search_path = public")
            check("INSERT INTO stud_emp (name,salary) VALUES ('Ada',42)")
            check("ALTER TABLE emp RENAME TO staff")
            check("CREATE TABLE emp (name text)")
            check("INSERT INTO emp VALUES ('replacement')")

            check("CREATE TABLE items (id int PRIMARY KEY, label text)")
            check("CREATE SEQUENCE ids")
            check("ALTER SEQUENCE ids OWNED BY items.id")
            check("CREATE INDEX labels ON items(label)")
            check("INSERT INTO items VALUES (1,'one')")
            check("CREATE VIEW item_view AS SELECT * FROM items")
            check("CREATE TABLE bindings (target regclass)")
            check("INSERT INTO bindings VALUES ('items'::regclass)")
            check("COMMENT ON TABLE items IS 'preserved'")
            check("ALTER TABLE items RENAME TO labels", "42P07")
            check("ALTER TABLE items RENAME TO ids", "42P07")
            check("ALTER TABLE items RENAME TO item_view", "42P07")
            check("CREATE ROLE observer")
            check("SET ROLE observer")
            check("ALTER TABLE items RENAME TO forbidden", "42501")
            check("RESET ROLE")
            check("DROP ROLE observer")
            check("BEGIN")
            check("ALTER TABLE items RENAME TO renamed")
            check("SELECT target::text FROM bindings")
            check("ROLLBACK")
            check("SELECT target::text FROM bindings")
            check("ALTER TABLE public.items RENAME TO renamed")
            check("CREATE TABLE items (id int, label text)")
            check("INSERT INTO items VALUES (1,'replacement')")
            check("INSERT INTO renamed VALUES (2,'two')")
            if native:
                check_shadowed = "ALTER TABLE renamed RENAME TO wrong"
                assert error_code(query(client, "CREATE TEMP TABLE renamed (value int)")) is None
                assert error_code(query(client, check_shadowed)) == "0A000"
                assert error_code(query(client, "DROP TABLE renamed")) is None
        check("SELECT target::text FROM bindings")
        check("SELECT obj_description('renamed'::regclass,'pg_class')")
        check("SELECT pg_get_indexdef('labels'::regclass)")
        check("SELECT * FROM item_view ORDER BY id")
        check("SELECT renamed.id,renamed.label FROM renamed ORDER BY id")
        check("SELECT * FROM items")
        check("SELECT name,salary FROM staff")
        check("SELECT name FROM person")
        check("SELECT inhparent::regclass::text FROM pg_inherits "
              "WHERE inhrelid='stud_emp'::regclass ORDER BY inhseqno")
        if restart:
            check("DROP VIEW item_view")
            check("DROP TABLE renamed")
            check("SELECT relname FROM pg_class WHERE relname='ids'")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-rename-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            actual = []
            for restart in (False, True):
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'relation rename observations matched PostgreSQL')


if __name__ == '__main__':
    main()
