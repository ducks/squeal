"""Check dynamic temporary table actions."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, reference_run=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        check("BEGIN")
        check("""DO $$BEGIN EXECUTE format($cmd$CREATE TEMP TABLE %I (v text CHECK (v <> %L)) ON COMMIT DROP$cmd$, 'generated', 'don''t'); END$$""")
        check("SAVEPOINT attempt")
        check("INSERT INTO generated VALUES ('don''t')", "23514")
        check("ROLLBACK TO attempt")
        check("""DO $$BEGIN EXECUTE format('CREATE TEMP TABLE bounded(x text CHECK (x < %L)) ON COMMIT DROP', (SELECT string_agg(i::text, ',') FROM generate_series(1,5) g(i))); END$$""")
        check("SELECT * FROM bounded")
        check("INSERT INTO generated VALUES ('ok')")
        check("SELECT * FROM generated")
        check("COMMIT")
        check("SELECT * FROM generated", "42P01")
        check("BEGIN")
        check("""DO $$BEGIN EXECUTE format('CREATE TEMP TABLE %I (v int)', 'another'); END$$""")
        check("INSERT INTO another VALUES (2)")
        check("ROLLBACK")
        check("SELECT * FROM another", "42P01")
        if not reference_run:
            events = query(client, """DO $$BEGIN EXECUTE format('CREATE TEMP TABLE blocked(i int); DROP TABLE blocked'); END$$""")
            assert error_code(events) == "0A000", events
            assert error_code(query(client, "SELECT * FROM blocked")) == "42P01"
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port, True) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'dynamic temporary table observations matched PostgreSQL')
