"""Check transactional ownership, session state, and identity options against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), code))

        check("CREATE SEQUENCE owned_seq START WITH 33")
        check("CREATE SEQUENCE independent")
        check("CREATE TABLE a (id serial, n int DEFAULT nextval('owned_seq'), "
              "k int DEFAULT nextval('independent'))")
        check("ALTER SEQUENCE owned_seq OWNED BY a.n")
        check("CREATE TABLE b (id int GENERATED ALWAYS AS IDENTITY (START WITH 44 INCREMENT BY 3))")
        for action in [None, "TRUNCATE a, b", "TRUNCATE a, b CONTINUE IDENTITY",
                       "TRUNCATE a, b RESTART IDENTITY"]:
            if action:
                check(action)
            for table in ['a', 'b']:
                check(f"INSERT INTO {table} DEFAULT VALUES")
                check(f"INSERT INTO {table} DEFAULT VALUES")
                check(f"SELECT * FROM {table} ORDER BY id")

        check("BEGIN")
        check("TRUNCATE a RESTART IDENTITY")
        check("INSERT INTO a DEFAULT VALUES")
        check("SELECT * FROM a")
        check("ROLLBACK")
        check("SELECT currval('owned_seq')")
        check("INSERT INTO a DEFAULT VALUES")
        check("SELECT * FROM a ORDER BY id")
        check("BEGIN")
        check("SAVEPOINT s")
        check("TRUNCATE a RESTART IDENTITY")
        check("SELECT setval('owned_seq', 78)")
        check("ROLLBACK TO s")
        check("SELECT nextval('owned_seq')")
        check("TRUNCATE a RESTART IDENTITY")
        check("SAVEPOINT after_restart")
        check("SELECT nextval('owned_seq')")
        check("TRUNCATE a RESTART IDENTITY")
        check("ROLLBACK TO after_restart")
        check("SELECT nextval('owned_seq')")
        check("COMMIT")
        check("SELECT nextval('owned_seq')")
        check("CREATE TABLE c (LIKE b INCLUDING IDENTITY)")
        check("INSERT INTO c DEFAULT VALUES")
        check("SELECT * FROM c")
        check("DROP TABLE a")
        check("SELECT nextval('owned_seq')", '42P01')
    return results


def main():
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        native = Server(base / 'native', base)
        try:
            actual = observe(native.port)
        finally:
            native.kill()
        for a, b in zip(expected,actual,strict=True):
            assert a == b, (a, b)
        print(len(actual), 'sequence restart observations matched PostgreSQL')


if __name__ == '__main__':
    main()
