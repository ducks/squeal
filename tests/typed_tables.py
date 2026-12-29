"""Compare typed tables and composite function signatures with PostgreSQL."""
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

        check("CREATE TYPE building AS (id integer, title text)")
        check("CREATE TABLE shops OF building (id WITH OPTIONS PRIMARY KEY, UNIQUE(title))")
        check("CREATE TABLE IF NOT EXISTS shops OF building")
        check("CREATE TABLE clinics OF building (title NOT NULL DEFAULT 'unknown')")
        alter = "ALTER TABLE shops ADD COLUMN extra text"
        result = query(client, alter)
        record(alter, result, "42809")
        assert next(e['fields']['M'] for e in result if e['tag'] == 'E') == "cannot add column to typed table"
        check("INSERT INTO shops VALUES (3,'west'),(6,'north')")
        check("INSERT INTO shops VALUES (3,'east')", "23505")
        check("INSERT INTO shops VALUES (7,'west')", "23505")
        check("INSERT INTO clinics(id) VALUES (14)")
        check("SELECT * FROM clinics")
        check("CREATE FUNCTION all_shops() RETURNS SETOF building LANGUAGE SQL AS $$ SELECT * FROM shops $$")
        check("SELECT * FROM all_shops() ORDER BY id")
        check("CREATE FUNCTION title_length(building) RETURNS int LANGUAGE SQL AS $$ SELECT length($1.title) $$")
        check("SELECT id,title_length(shops) FROM shops ORDER BY id")
        check("SELECT relname, reloftype::regtype::text FROM pg_class WHERE relname IN ('clinics','shops') ORDER BY relname")
        check("CREATE TABLE bad OF building (unknown NOT NULL)", "42703")
        check("CREATE TABLE repeated OF building (title NOT NULL, title DEFAULT 'x')", "42701")
        for command in ("ADD COLUMN x int", "DROP COLUMN title",
                        "RENAME COLUMN title TO x", "ALTER COLUMN title TYPE varchar"):
            check("ALTER TABLE shops " + command, "42809")
        check("DROP TYPE building RESTRICT", "2BP01")
        check("BEGIN")
        check("DROP TYPE building CASCADE")
        check("ROLLBACK")
        check("SELECT count(*) FROM all_shops()")
        check("DROP TYPE building CASCADE")
        check("SELECT * FROM clinics", "42P01")
        check("CREATE TYPE restored AS (label text)")
        check("CREATE TABLE saved OF restored")
        check("INSERT INTO saved VALUES ('persistent')")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-typed-tables-') as temp:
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
                events = query(client, "SELECT label FROM saved")
                assert rows(events) == [['persistent']], events
                assert error_code(query(client, "DROP TYPE restored")) == '2BP01'
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'typed table observations matched PostgreSQL')


if __name__ == '__main__':
    main()
