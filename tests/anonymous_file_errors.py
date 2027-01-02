"""Compare anonymous executions with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), [e['fields']['M'] for e in events if e['tag']=='N'], details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE items(x oid)")
            check("INSERT INTO items VALUES (556)")
            check("SELECT lo_from_bytea(556,'value')")
        check("DO $$ DECLARE item oid; BEGIN SELECT s.x INTO item FROM items s; PERFORM lo_get(item); RAISE NOTICE 'read %',item; EXCEPTION WHEN undefined_object THEN RAISE NOTICE 'not found'; END $$")
        check("DO $$ BEGIN PERFORM lo_get(199); EXCEPTION WHEN undefined_object THEN RAISE NOTICE 'caught'; END $$")
        check("DO $$ BEGIN PERFORM lo_get(199); EXCEPTION WHEN undefined_file THEN RAISE NOTICE 'wrong'; END $$","42704")
        check("DO $$ DECLARE n integer; BEGIN SELECT 7 INTO n; PERFORM n/0; EXCEPTION WHEN division_by_zero THEN RAISE NOTICE 'div by zero'; END $$")
        check(f"DO $$ DECLARE oid_var oid; BEGIN SELECT x INTO oid_var FROM items; PERFORM lo_export(oid_var,'{base}/missing/path'); EXCEPTION WHEN undefined_file THEN RAISE NOTICE 'cannot write'; END $$")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        base=root
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint,extra=['--copy-scratch-dir',str(base)])
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'anonymous execution observations matched PostgreSQL')
