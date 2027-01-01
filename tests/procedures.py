"""Compare empty PL/pgSQL procedure calls, catalog identity and DDL with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE PROCEDURE ping(n int) AS $$ BEGIN END; $$ LANGUAGE plpgsql")
            check("CREATE PROCEDURE ping(text) LANGUAGE plpgsql AS $$begin /* noop */ end$$")
            check("CREATE OR REPLACE PROCEDURE ping(n int) LANGUAGE plpgsql AS $$begin end;$$")
            check("CREATE PROCEDURE ping(int) LANGUAGE plpgsql AS $$begin end;$$", '42723')
            check("CREATE FUNCTION ping(int) RETURNS int LANGUAGE sql AS 'select 1'", '42723')
            check("CREATE OR REPLACE FUNCTION ping(int) RETURNS int LANGUAGE sql AS 'select 1'", '42809')
            check("CALL ping(3)")
            check("CALL public.ping('abc')")
            check("CALL ping(1/0)", '22012')
            check("CALL ping()", '42883')
            check("SELECT ping(42)", '42809')
            check("SELECT * FROM ping(42)", '42809')
            check("DROP PROCEDURE ping", '42725')
            check("DROP PROCEDURE IF EXISTS ping", '42725')
            check("DROP ROUTINE IF EXISTS ping", '42725')
            check("DROP FUNCTION ping(int)", '42809')
            check("CREATE FUNCTION twice(n int) RETURNS int LANGUAGE sql AS 'SELECT n + n'")
            check("CALL twice(1)", '42809')
            check("DROP PROCEDURE IF EXISTS twice(int)", '42809')
            check("CREATE PROCEDURE probe() LANGUAGE plpgsql AS $$begin end;$$")
        else:
            check("SELECT proname,prokind,proargtypes,pronargs,prorettype,prolang,prosrc "
                  "FROM pg_proc WHERE proname IN ('ping','probe','twice') ORDER BY proname,prosrc")
            check("CALL probe()")
            check("CALL ping(twice(2))")
            check("CALL ping('abc'::text)")
            check("BEGIN")
            check("DROP PROCEDURE IF EXISTS ping(text)")
            check("ROLLBACK")
            check("CALL ping('hello'::text)")
            check("DROP PROCEDURE ping(int)")
            check("DROP ROUTINE IF EXISTS ping")
            check("DROP PROCEDURE IF EXISTS ping(int)")
            check("DROP ROUTINE IF EXISTS twice(int)")
            check("CREATE FUNCTION probe(int) RETURNS int LANGUAGE sql AS 'SELECT 5'")
            check("DROP ROUTINE probe", '42725')
            check("DROP PROCEDURE probe")
            check("DROP FUNCTION probe")
            check("DROP PROCEDURE IF EXISTS probe")
            check("DROP ROUTINE IF EXISTS probe")
            check("CREATE AGGREGATE tally(int) (stype=int,sfunc=int4pl)")
            check("DROP ROUTINE tally(int)")
            check("CALL probe()", '42883')
    return records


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
            print(layout, len(actual), 'procedure observations matched PostgreSQL')
