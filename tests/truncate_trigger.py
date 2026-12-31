"""Compare TRUNCATE statement triggers and atomicity with PostgreSQL."""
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), code))

        table = '"A ""Test"""'
        check(f'CREATE TABLE {table} (k int)')
        check('CREATE TABLE audit (op text, lvl text, phase text, arg text, arg2 text, '
              'tbl name, n bigint, trig name, nargs int)')
        check("""CREATE FUNCTION logger() RETURNS trigger AS $$
                 DECLARE tally bigint;
                 BEGIN
                    EXECUTE 'SELECT COUNT(*) FROM ' || quote_ident(TG_TABLE_NAME) INTO tally;
                    INSERT INTO audit VALUES
                       (TG_OP, TG_LEVEL, TG_WHEN, TG_ARGV[0], TG_ARGV[1],
                        TG_TABLE_NAME, tally, TG_NAME, TG_NARGS);
                    RETURN NULL;
                 END; $$ LANGUAGE plpgsql""")
        check(f"CREATE TRIGGER a BEFORE TRUNCATE ON {table} FOR EACH STATEMENT "
              "EXECUTE PROCEDURE logger('pre','two')")
        check(f"CREATE TRIGGER b AFTER TRUNCATE ON {table} FOR EACH STATEMENT "
              "EXECUTE FUNCTION logger('post')")
        check(f"INSERT INTO {table} VALUES (1),(3),(6)")
        check("SELECT * FROM audit")
        check("BEGIN")
        check(f"TRUNCATE {table}")
        check("SELECT * FROM audit ORDER BY trig")
        check("ROLLBACK")
        check("SELECT * FROM audit")
        check("""CREATE FUNCTION fail() RETURNS trigger LANGUAGE plpgsql AS $$
                 BEGIN RAISE EXCEPTION 'abort'; END $$""")
        check(f"CREATE TRIGGER z AFTER TRUNCATE ON {table} EXECUTE FUNCTION fail()")
        check(f"TRUNCATE {table}", "P0001")
        check(f"SELECT count(*) FROM {table}")
        check("SELECT * FROM audit")
        check(f"DROP TRIGGER z ON {table}")
        check(f"TRUNCATE {table}")
        check("SELECT * FROM audit ORDER BY trig")
        check(f"DROP TRIGGER a ON {table}")
        check("TRUNCATE audit")
        check(f"TRUNCATE {table}")
        check("SELECT * FROM audit")
        check(f"DROP TABLE {table}")
        check("DROP TABLE audit")
        check("DROP FUNCTION logger()")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'TRUNCATE trigger observations matched PostgreSQL')
