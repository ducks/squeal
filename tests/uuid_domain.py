"""Compare UUID domain checks with PostgreSQL, including restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            if code == "23514":
                error = next(e["fields"] for e in events if e["tag"] == "E")
                results.append((error["M"], error.get("n")))
            results.append((sql, code, rows(events),
                            [e["command"] for e in events if e["tag"] == "C"]))

        zero = "'00000000-0000-0000-0000-000000000000'"
        one = "'00000000-0000-0000-0000-000000000001'"
        if not restart:
            check("CREATE SCHEMA garden")
            check("CREATE DOMAIN garden.plain AS uuid")
            check("CREATE DOMAIN garden.bad AS uuid CHECK(garden.missing(VALUE))", "42883")
            check("CREATE FUNCTION garden.valid(uuid) RETURNS boolean LANGUAGE SQL "
                  f"AS $$SELECT $1 <> {zero}::uuid$$")
            check("CREATE DOMAIN garden.plant AS uuid CHECK(garden.valid(VALUE))")
            check("CREATE FUNCTION garden.wrong(uuid) RETURNS integer LANGUAGE SQL AS $$SELECT 1$$")
            check("CREATE DOMAIN garden.bad AS uuid CHECK(garden.wrong(VALUE))", "42804")
            check("CREATE TABLE garden.ids (id garden.plant)")
            check(f"INSERT INTO garden.ids VALUES ({one}), (NULL)")
            check(f"INSERT INTO garden.ids VALUES ({one}), ({zero})", "23514")
            check(f"UPDATE garden.ids SET id = {zero}::uuid", "23514")
            check("CREATE FUNCTION garden.no_null(uuid) RETURNS boolean LANGUAGE plpgsql "
                  "AS $$BEGIN RETURN $1 IS NOT NULL; END;$$")
            check("CREATE DOMAIN garden.required AS uuid CHECK(garden.no_null(VALUE))")
            check("CREATE TABLE garden.flowers (n integer, id garden.required)")
            check("INSERT INTO garden.flowers(n) VALUES (1)", "23514")
            check("CREATE DOMAIN exterior AS uuid CHECK(garden.valid(VALUE))")
        check("SELECT typname, typbasetype::regtype FROM pg_type "
              "WHERE typnamespace = 'garden'::regnamespace AND typtype = 'd' ORDER BY typname")
        check("SELECT id::uuid FROM garden.ids ORDER BY id::uuid")
        check(f"SELECT {zero}::garden.plain, {one}::garden.plant, NULL::garden.plant")
        check(f"SELECT {zero}::garden.plant", "23514")
        check(f"SELECT {one}::garden.required")
        check("SELECT NULL::garden.required", "23514")
        check("SELECT '{NULL}'::garden.required[]", "23514")
        check(f"INSERT INTO garden.ids VALUES ({zero}::uuid)", "23514")
        check("DROP FUNCTION garden.valid(uuid)", "2BP01")
        if not restart:
            check("BEGIN")
            check("CREATE OR REPLACE FUNCTION garden.valid(uuid) RETURNS boolean "
                  "LANGUAGE SQL AS $$SELECT false$$")
            check("CREATE DOMAIN temporary_check AS uuid CHECK(garden.valid(VALUE))")
            check(f"SELECT {one}::temporary_check", "23514")
            check("ROLLBACK")
        else:
            check("DROP DOMAIN exterior")
            check("DROP SCHEMA garden CASCADE")
            check("SELECT count(*) FROM pg_type WHERE typname='plant'")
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
            print(layout, len(actual), 'UUID domain observations matched PostgreSQL')
