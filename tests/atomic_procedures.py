"""Compare schema-bound SQL procedure blocks and dependency checks."""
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
            check("CREATE TABLE sink (a int,b text)")
            check("CREATE PROCEDURE put(a1 int,note text) LANGUAGE SQL BEGIN ATOMIC "
                  "INSERT INTO sink VALUES (a1,note); END;")
            check("CREATE PROCEDURE empty_block(a text) BEGIN ATOMIC END;")
            check("CREATE PROCEDURE multiple(a1 text) BEGIN ATOMIC INSERT INTO sink VALUES (1,a1); "
                  "INSERT INTO sink VALUES (2,'str'); END;")
            check("CREATE PROCEDURE unsupported() LANGUAGE SQL BEGIN ATOMIC CREATE TABLE bad(i int); END;","0A000")
            check("CREATE PROCEDURE absent() BEGIN ATOMIC INSERT INTO missing VALUES(1); END;", "42P01")
            check("CALL put(5,'test')")
            check("CALL multiple('once')")
            check("DROP TABLE sink","2BP01")
        else:
            check("CALL put(6,'again')")
            check("BEGIN")
            check("CALL multiple('rolled back')")
            check("ROLLBACK")
        check("CALL empty_block('ok')")
        check("SELECT proname,prosrc,pg_get_functiondef(oid) FROM pg_proc WHERE pronamespace=2200 ORDER BY proname")
        check("SELECT * FROM sink ORDER BY a,b")
        if restart:
            check("DROP PROCEDURE put, multiple, empty_block")
            check("DROP TABLE sink")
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
            print(layout, len(actual), 'SQL-standard procedure observations matched PostgreSQL')
