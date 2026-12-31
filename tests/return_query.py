"""Check late-bound RETURN QUERY results and function drop atomicity."""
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
            messages = [tuple(e["fields"].get(k) for k in "C")
                        for e in events if e["tag"] in ("E", "N")]
            results.append((sql, rows(events), messages))

        signature = "(OUT k integer, OUT v text) RETURNS SETOF record LANGUAGE plpgsql"
        check(f"CREATE FUNCTION items {signature} AS $$ BEGIN RETURN QUERY SELECT id, info FROM inventory ORDER BY id; END $$")
        check("SELECT * FROM items()", "42P01")
        check("CREATE TABLE inventory (id int, info text)")
        check("SELECT * FROM items()")
        check("INSERT INTO inventory VALUES (3,'three'),(1,'one')")
        check("SELECT k,v FROM items()")
        check(f"CREATE FUNCTION bad {signature} AS $$ BEGIN RETURN QUERY SELECT info,id FROM inventory; END $$")
        check("SELECT * FROM bad()", "42804")
        check("DROP FUNCTION items(), absent()", "42883")
        check("SELECT * FROM items()")
        check("DROP FUNCTION items(), bad()")
        check("SELECT * FROM items()", "42883")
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
        print(len(actual), 'RETURN QUERY observations matched PostgreSQL')


if __name__ == '__main__':
    main()
