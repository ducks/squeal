"""Compare partition key visibility with PostgreSQL."""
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
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE labels(a int,b int) PARTITION BY LIST ((a+0))")
            check("CREATE TABLE branch PARTITION OF labels FOR VALUES IN (1) PARTITION BY RANGE(b)")
            check("CREATE TABLE leaf PARTITION OF branch FOR VALUES FROM (2) TO (5)")
            check("CREATE ROLE limited")
            check("GRANT SELECT (a) ON branch TO limited")
            check("GRANT INSERT ON labels TO limited")
            check("SET ROLE limited")
            check("INSERT INTO branch VALUES (1,3)", "42501")
            check("INSERT INTO labels VALUES (1,1)", "23514")
            check("INSERT INTO labels VALUES (1,3)")
            check("RESET ROLE")
            check("GRANT SELECT (b) ON branch TO limited")
            check("GRANT SELECT (a,b) ON labels TO limited")
        check("SELECT relacl FROM pg_class WHERE relname='branch'")
        check("SELECT attname,attacl IS NOT NULL FROM pg_attribute WHERE attrelid='branch'::regclass AND attnum>0 ORDER BY attnum")
        check("SET ROLE limited")
        check("INSERT INTO labels VALUES (1,1)", "23514")
        check("INSERT INTO labels VALUES (2,1)", "23514")
        check("RESET ROLE")
        if restart:
            check("GRANT SELECT ON labels TO limited")
            check("REVOKE SELECT (b) ON branch FROM limited")
            check("SET ROLE limited")
            check("INSERT INTO labels VALUES (2,1)", "23514")
            check("INSERT INTO labels VALUES (1,1)", "23514")
            check("RESET ROLE")
            check("SELECT * FROM labels")
            check("REVOKE ALL ON branch FROM limited")
            check("REVOKE ALL ON labels FROM limited")
            check("DROP ROLE limited")
            check("DROP TABLE labels")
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
            print(layout, len(actual), 'partition key visibility observations matched PostgreSQL')
