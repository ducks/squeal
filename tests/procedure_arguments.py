"""Compare named procedure arguments, defaults and variadic calls."""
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
            check("CREATE TABLE audit (i int, b text)")
            check("CREATE PROCEDURE pair(a int, b text, c int DEFAULT 100) LANGUAGE SQL AS $$"
                  "INSERT INTO audit VALUES (a,b); INSERT INTO audit VALUES (c,b); $$")
            check("CREATE PROCEDURE difference(OUT a int, IN b int, IN c int) LANGUAGE SQL AS $$ SELECT b-c; $$")
            check("CREATE PROCEDURE add_two(a OUT int, VARIADIC b int[]) LANGUAGE SQL AS $$ SELECT b[1]+b[2] $$")
            check("CREATE PROCEDURE wrong(a VARIADIC int[], b OUT int) LANGUAGE SQL AS $$SELECT a[1]$$","42P13")
            check("CREATE PROCEDURE wrong(a int DEFAULT 42, b OUT int) LANGUAGE SQL AS $$SELECT a$$","42P13")
            check("CALL pair(2,'all',7)")
            check("CALL pair(4,'fewer')")
            check("CALL pair(5,b=>'named')")
            check("CALL pair(b=>'reverse', a=>6)")
            check("CALL pair(b=>'absent')","42883")
            check("CALL pair(1, a=>2)","42883")
            check("CALL pair(a=>1, a=>2)","42601")
            check("CALL pair(a=>1, 'later')","42601")
        else:
            check("CALL pair(b:='restart',a:=9)")
            check("CALL pair(c=>42,b=>'explicit',a=>10)")
        check("CALL difference(a=>null,b=>8,c=>2)")
        check("CALL difference(null, 7, c=>2)")
        check("CALL difference(null, c=>4, b=>11)")
        check("CALL difference(b=>8,c=>2,a=>1/0)")
        check("CALL add_two(NULL,11,12,13)")
        check("SELECT * FROM audit ORDER BY b,i")
        check("SELECT proname, pronargdefaults, pg_get_function_arguments(oid), "
              "pg_get_functiondef(oid) FROM pg_proc WHERE pronamespace=2200 ORDER BY proname")
        if restart:
            check("DROP PROCEDURE pair,difference,add_two")
            check("DROP TABLE audit")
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
            print(layout, len(actual), 'procedure argument observations matched PostgreSQL')
