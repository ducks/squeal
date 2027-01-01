"""Compare routine display and SQL definitions against PostgreSQL."""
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
            check("CREATE PROCEDURE describe_item(a int, text) LANGUAGE SQL AS $$ SELECT a $$")
            check("CREATE PROCEDURE describe_item(n text) LANGUAGE plpgsql AS $$ BEGIN END $$")
            check("CREATE FUNCTION describe_number(a int) RETURNS int LANGUAGE SQL AS $$ SELECT a $$")
            check("CREATE FUNCTION describe_opts(a int) RETURNS int LANGUAGE SQL IMMUTABLE STRICT "
                  "PARALLEL SAFE AS $$ SELECT a $$")
            check("CREATE PROCEDURE describe_quote(t text) LANGUAGE SQL AS $$ SELECT '$procedure$' $$")
        check("SELECT proname, pg_get_function_result(oid), pg_get_function_arguments(oid), "
              "pg_get_functiondef(oid) FROM pg_proc WHERE proname LIKE 'describe_%' "
              "ORDER BY proname,pronargs")
        check("SELECT pg_get_functiondef('describe_number'::regproc)")
        check("SELECT pg_get_functiondef(999999),pg_get_function_result(999999)")
        check("SELECT pg_get_function_result(1598),pg_get_function_result(2165)")
        if restart:
            check("DROP PROCEDURE describe_item(int,text)")
            check("SELECT pg_get_functiondef('describe_item'::regproc)")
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
            print(layout, len(actual), 'routine description observations matched PostgreSQL')
