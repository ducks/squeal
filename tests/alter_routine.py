"""Verify routine alterations with mixed overloads and rollback."""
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
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        listing = ("SELECT proname,prokind,proargtypes,provolatile,proisstrict FROM pg_proc "
                   "WHERE pronamespace=2200 ORDER BY proname,prokind")
        if not restart:
            check("CREATE PROCEDURE sample(n int) LANGUAGE SQL AS $$SELECT n$$")
            check("CREATE FUNCTION sample(n text) RETURNS text LANGUAGE SQL AS $$SELECT n$$")
            check("CREATE FUNCTION plus_one(n int) RETURNS int LANGUAGE SQL AS $$SELECT n+1$$")
            check("ALTER PROCEDURE sample(int) STRICT","42P13")
            check("ALTER FUNCTION sample(int) VOLATILE","42809")
            check("ALTER PROCEDURE plus_one(int) VOLATILE","42809")
            check("ALTER PROCEDURE missing(int) VOLATILE","42883")
            check("ALTER ROUTINE sample RENAME TO collision", "42725")
            check("ALTER ROUTINE sample(int) RENAME TO sample_new")
            check("ALTER ROUTINE sample_new RENAME TO sample_back")
            check("ALTER PROCEDURE sample_back RENAME TO sample_new")
            check("ALTER ROUTINE plus_one(int) RENAME TO inc")
            check("ALTER ROUTINE inc(int) IMMUTABLE")
            check("ALTER PROCEDURE sample_new(int) RENAME TO inc","42723")
            check("ALTER FUNCTION inc(int) STRICT")
            check("CALL sample_new(1)")
            check("CALL sample(1)","42883")
        else:
            check("BEGIN")
            check("ALTER PROCEDURE sample_new(int) RENAME TO sample_old")
            check("ALTER ROUTINE inc(int) STABLE")
            check(listing)
            check("ROLLBACK")
            check("CALL sample_new(2)")
        check("SELECT inc(2), inc(NULL), sample('hello'::text)")
        check(listing)
        if restart:
            check("DROP ROUTINE inc(int),sample(text),sample_new(int)")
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
            print(layout, len(actual), 'routine alteration observations matched PostgreSQL')
