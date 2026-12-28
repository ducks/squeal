"""Compare named relation lookups with PostgreSQL."""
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
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE SCHEMA branch")
        check("CREATE SCHEMA archive")
        check("CREATE TABLE staff (id int)")
        check("CREATE TABLE branch.staff (id int)")
        check("INSERT INTO public.staff VALUES (90)")
        check("INSERT INTO branch.staff VALUES (1),(2)")
        check("SELECT * FROM staff")
        check("SELECT staff.id FROM branch.staff ORDER BY id")
        check("BEGIN")
        check("SET LOCAL search_path TO branch")
        check("SELECT * FROM staff ORDER BY id")
        check("SELECT * FROM public.staff")
        check("ROLLBACK")
        check("SELECT * FROM staff")
        check("SET search_path TO archive, branch")
        check("SHOW search_path")
        check("SELECT * FROM staff ORDER BY id")
        check("CREATE TABLE saved AS SELECT * FROM branch.staff")
        check("CREATE TABLE staff (id int)")
        check("INSERT INTO staff VALUES (32)")
        check("SELECT * FROM staff")
        check("SELECT * FROM saved ORDER BY id")
        check("SET search_path TO branch")
        check("CREATE VIEW staff_view AS SELECT id FROM staff")
        check("SELECT * FROM staff_view ORDER BY id")
        check("UPDATE staff SET id = 15 WHERE id = 2")
        check("RESET search_path")
        check("SELECT * FROM branch.staff_view ORDER BY id")
        check("SELECT * FROM archive.staff")
        check("SELECT relname FROM pg_class WHERE relnamespace=(SELECT oid FROM pg_namespace WHERE nspname='branch') ORDER BY relname")
        check("SELECT * FROM saved", "42P01")
        check("DROP SCHEMA branch", "2BP01")
        check("BEGIN")
        check("DROP SCHEMA branch CASCADE")
        check("ROLLBACK")
        check("SELECT * FROM branch.staff_view ORDER BY id")
        check("DROP SCHEMA branch CASCADE")
        check("SELECT * FROM branch.staff", "42P01")
        check("CREATE SCHEMA branch")
        check("CREATE TABLE branch.staff(id int)")
        check("SELECT * FROM branch.staff")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-named-relations-') as temp:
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
        server = Server(base / 'store', base)
        try:
            with closing(NamedClient(server.port)) as client:
                events = query(client, "SELECT id FROM archive.saved ORDER BY id")
                assert rows(events) == [['1'], ['2']], events

        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'namespace observations matched PostgreSQL')


if __name__ == '__main__':
    main()
