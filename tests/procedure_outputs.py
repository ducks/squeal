"""Check SQL procedure output rows and argument modes against PostgreSQL."""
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

        if not restart:
            check("CREATE TABLE audit (n int)")
            check("CREATE PROCEDURE pair(INOUT a int, INOUT b int) LANGUAGE SQL AS $$SELECT 1,2;$$")
            check("CREATE PROCEDURE difference(OUT a int, IN b int, IN c int) LANGUAGE SQL AS $$ SELECT b-c $$")
            check("CREATE PROCEDURE action(OUT a int) LANGUAGE SQL AS $$ INSERT INTO audit VALUES (11); SELECT 1;$$")
            check("CREATE PROCEDURE echo_both(INOUT a anyelement, OUT b anyelement) LANGUAGE SQL AS $$ SELECT $1,$1;$$")
            check("CREATE PROCEDURE wrap_array(a anyelement, OUT b anyelement, OUT c anyarray) LANGUAGE SQL AS $$ SELECT $1, ARRAY[$1]; $$")
            check("CALL pair(NULL,NULL)")
            check("CALL difference(null, 7,4)")
            check("CALL difference(1,2)", "42883")
            check("CALL action(1/0)")
            check("CALL action(1.0/0)", "42883")
        else:
            check("CALL pair(1/0,3)", "22012")
            check("CALL action(NULL)")
            check("SELECT * FROM audit")
        check("CALL echo_both(42,null)")
        check("CALL echo_both(42.5,null)")
        check("CALL wrap_array(3,null,null)")
        check("CALL wrap_array(3.1,null,null)")
        check("SELECT proname, prorettype::oid, pronargs, proargtypes, proallargtypes, proargmodes, "
              "pg_get_function_arguments(oid) FROM pg_proc WHERE pronamespace=2200 ORDER BY proname")
        if restart:
            check("CREATE PROCEDURE difference(a int, b int, c int) LANGUAGE SQL AS $$ SELECT a+b-c $$")
            check("DROP PROCEDURE difference", "42725")
            check("DROP PROCEDURE difference(int,int,int)", "42725")
            for mode in ["in","out"]:
                check("BEGIN")
                check(f"DROP PROCEDURE difference({mode} int,int,int)")
                check("DROP PROCEDURE difference(int,int,int)")
                check("ROLLBACK")
            check("DROP PROCEDURE difference(in int,int,int)")
            check("DROP PROCEDURE action()")
            check("DROP PROCEDURE difference(int,int)")
            check("DROP PROCEDURE pair(int,int)")
            check("DROP PROCEDURE echo_both,wrap_array")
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
            print(layout, len(actual), 'procedure output observations matched PostgreSQL')
