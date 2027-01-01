"""Compare SQL procedure arguments, nested calls and atomic writes with PostgreSQL."""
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

        listing = "SELECT * FROM audit ORDER BY i, label"
        if not restart:
            check("CALL nonexistent()", '42883')
            check("CALL random()", '42809')
            check("CALL sum(1)", '42809')
            check("CALL version()", '42809')
            check("CREATE PROCEDURE p() LANGUAGE SQL STRICT AS $$ SELECT 1 $$", '42P13')
            check("CREATE PROCEDURE p() LANGUAGE SQL WINDOW AS $$ SELECT 1 $$", '42P13')
            check("CREATE PROCEDURE p() LANGUAGE SQL AS $$ SELECT $0 $$", '42P02')
            check("CREATE TABLE audit (i int, label text)")
            check("CREATE PROCEDURE log_item(x text) LANGUAGE SQL AS $$ INSERT INTO audit VALUES (1, x); $$")
            check("CREATE PROCEDURE log_pair(y text) LANGUAGE SQL AS $$ "
                  "CALL log_item(y); CALL log_item($1 || '!'); $$")
            check("CREATE PROCEDURE work(n int, x text) LANGUAGE SQL AS $$ "
                  "INSERT INTO audit VALUES (n, x); INSERT INTO audit VALUES (2*n, $2); SELECT 1/n; $$")
            check("CREATE PROCEDURE observe(a int,b anyelement) LANGUAGE SQL AS $$ SELECT NULL::int $$")
            check("CREATE PROCEDURE compare(a text,b text) LANGUAGE SQL AS $$ SELECT a=b; $$")
            check("CALL observe(1,2)")
            check("CALL compare(least('a','b'),'b')")
            check("CALL log_item('abc' || 'def')")
            check("CALL log_pair('two')")
            check("CALL work(0, 'bad')", '22012')
            check(listing)
            check("SELECT log_item('text')", '42809')
        else:
            check(listing)
            check("BEGIN")
            check("CALL log_pair('rolled back')")
            check(listing)
            check("ROLLBACK")
            check("CALL log_item(NULL)")
            check("CALL work(7, 'twice')")
            check("CALL log_pair('three')")
            check(listing)
            check("CREATE OR REPLACE PROCEDURE log_item(x text) LANGUAGE SQL AS $$ INSERT INTO audit VALUES (9,$1) $$")
            check("CALL log_pair('changed')")
            check(listing)
            check("DROP PROCEDURE log_item")
            check("DROP PROCEDURE log_pair, work, observe, compare")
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
            print(layout, len(actual), 'SQL procedure observations matched PostgreSQL')
