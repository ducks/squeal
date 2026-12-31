"""Compare dependency traversal, notices and rollback with PostgreSQL."""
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
            messages = [tuple(e["fields"].get(k) for k in "CMDHP")
                        for e in events if e["tag"] in ("E", "N")]
            results.append((sql, rows(events), messages))

        check("CREATE TABLE parts (k int) PARTITION BY LIST (k)")
        check("TRUNCATE ONLY parts", "42809")
        check("DROP TABLE parts")
        check("SELECT nextval('gone')", "42P01")
        check("CREATE TABLE root (id int PRIMARY KEY)")
        check("CREATE TABLE zed (id int PRIMARY KEY)")
        check("ALTER TABLE zed ADD FOREIGN KEY (id) REFERENCES root")
        check("CREATE TABLE alpha (id int REFERENCES root)")
        check("CREATE TABLE beta (id int REFERENCES zed)")
        for name in ("root", "zed", "alpha", "beta"):
            check(f"INSERT INTO {name} VALUES (4)")
        check("TRUNCATE root RESTRICT", "0A000")
        check("TRUNCATE zed, root", "0A000")
        check("SELECT * FROM root")
        check("BEGIN")
        check("TRUNCATE root CASCADE")
        check("SELECT * FROM beta")
        check("ROLLBACK")
        check("SELECT * FROM beta")
        check("CREATE TABLE base (i int)")
        check("CREATE TABLE leaf () INHERITS (base)")
        check("CREATE TABLE twig () INHERITS (leaf)")
        check("INSERT INTO leaf VALUES (1)")
        check("INSERT INTO twig VALUES (2)")
        check("TRUNCATE ONLY base, ONLY leaf")
        check("SELECT * FROM base")
        check("DROP TABLE base CASCADE")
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
        print(len(actual), 'truncate observations matched PostgreSQL')


if __name__ == '__main__':
    main()
