"""Compare staged INSERT tuple positions and anonymous RETURNING loops."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE history (n int) WITH (fillfactor=10,autovacuum_enabled=false)")
            check("INSERT INTO history VALUES(10),(11) RETURNING ctid,n,ctid")
            check("DO $$ DECLARE loc tid; BEGIN LOOP "
                  "INSERT INTO history VALUES (15) RETURNING ctid INTO loc; "
                  "EXIT WHEN loc > tid '(2,0)'; END LOOP; END; $$")
            check("SELECT count(*) FROM history")
            check("INSERT INTO history VALUES (41) RETURNING n,ctid")
            check("DELETE FROM history WHERE n=11")
            check("INSERT INTO history VALUES (42),(43) RETURNING ctid,*")
            check("CREATE TABLE single_value (v int NOT NULL)")
            check("DO $$ DECLARE val int; BEGIN LOOP "
                  "INSERT INTO single_value VALUES(31) RETURNING v INTO val; "
                  "EXIT WHEN val >= 30; END LOOP; END; $$")
            check("SELECT * FROM single_value")
            check("CREATE TABLE unique_value(v int PRIMARY KEY)")
            check("DO $$ DECLARE val int; BEGIN LOOP "
                  "INSERT INTO unique_value VALUES(1) RETURNING v INTO val; "
                  "EXIT WHEN val=2; END LOOP; END; $$", "23505")
            check("SELECT * FROM unique_value")
            check("BEGIN")
            check("DO $$ DECLARE val int; BEGIN LOOP "
                  "INSERT INTO single_value VALUES(32) RETURNING v INTO val; "
                  "EXIT WHEN val=32; END LOOP; END; $$")
            check("ROLLBACK")
        check("SELECT * FROM single_value")
        check("SELECT ctid,n FROM history ORDER BY ctid")
        if restart:
            check("INSERT INTO history VALUES (45) RETURNING ctid")
            check("INSERT INTO history SELECT i FROM generate_series(1,2) t(i) RETURNING ctid,n")
            check("SELECT ctid,n FROM history ORDER BY ctid")
    return results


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
            print(layout, len(actual), 'RETURNING loop observations matched PostgreSQL')
        server = Server(root / "limits", root)
        try:
            with closing(NamedClient(server.port)) as client:
                assert not error_code(query(client, "CREATE TABLE bounded(n int)"))
                block = ("DO $$ DECLARE t tid; BEGIN LOOP "
                         "INSERT INTO bounded VALUES(11) RETURNING ctid INTO t; "
                         "EXIT WHEN false; END LOOP; END; $$")
                assert error_code(query(client, block)) == '54000'
                assert rows(query(client, "SELECT count(*) FROM bounded")) == [['0']]
        finally:
            server.kill()
