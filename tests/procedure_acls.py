"""Compare invocation privileges, target rights and restart."""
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
            check("CREATE TABLE sink(i int, note text)")
            check("CREATE PROCEDURE write_it(label text) LANGUAGE SQL AS $$ INSERT INTO sink VALUES (1,label); $$")
            check("CREATE USER writer")
            check("SET ROLE writer")
            check("CALL write_it('no table access')", "42501")
            check("RESET ROLE")
            check("GRANT INSERT ON sink TO writer")
            check("SET ROLE writer")
            check("CALL write_it('public')")
            check("RESET ROLE")
            check("CREATE PROCEDURE chain() LANGUAGE SQL AS $$ INSERT INTO sink VALUES (2,'first'); CALL write_it('nested'); $$")
            check("REVOKE EXECUTE ON PROCEDURE write_it(text) FROM PUBLIC")
            check("SET ROLE writer")
            check("CALL write_it('no execute')", "42501")
            check("CALL chain()", "42501")
            check("RESET ROLE")
            check("GRANT EXECUTE ON PROCEDURE write_it(text) TO writer")
            check("SET ROLE writer")
            check("CALL chain()")
            check("RESET ROLE")
            check("DROP PROCEDURE chain()")
            check("ALTER ROUTINE write_it(text) RENAME TO log_action")
        else:
            check("BEGIN")
            check("REVOKE EXECUTE ON PROCEDURE log_action(text) FROM writer")
            check("ROLLBACK")
        check("SET ROLE writer")
        check("CALL log_action('granted')")
        check("RESET ROLE")
        check("SELECT * FROM sink ORDER BY note")
        if restart:
            check("REVOKE INSERT ON sink FROM writer")
            check("SET ROLE writer")
            check("CALL log_action('no insert')", "42501")
            check("RESET ROLE")
            check("DROP PROCEDURE log_action")
            check("DROP TABLE sink")
            check("DROP USER writer")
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
            print(layout, len(actual), 'procedure privilege observations matched PostgreSQL')
