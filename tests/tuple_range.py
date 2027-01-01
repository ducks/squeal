"""Compare multi-column range routing and expression bounds with PostgreSQL."""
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
                       if e['tag'] == 'E' and code == '23514']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        scan = "SELECT tableoid::regclass, * FROM parcels"
        if not restart:
            check("CREATE TABLE grid (a int, b text, c int) PARTITION BY RANGE (a, b, c)")
            check("CREATE TABLE bad_grid PARTITION OF grid FOR VALUES "
                  "FROM (1, MINVALUE, 4) TO (2, 'x', 9)", '42804')
            check("CREATE TABLE bad_grid PARTITION OF grid FOR VALUES "
                  "FROM (1, 'a', 2) TO (2, 'x')", '42P16')
            check("CREATE TABLE bad_grid PARTITION OF grid FOR VALUES "
                  "FROM (1, NULL, 2) TO (2, 'x', 2)", '42P17')
            check("CREATE TABLE low_grid PARTITION OF grid FOR VALUES "
                  "FROM (1, MINVALUE, MINVALUE) TO (2, 'x', 9)")
            check("CREATE TABLE high_grid PARTITION OF grid FOR VALUES "
                  "FROM (2, 'x', 9) TO (MAXVALUE, MAXVALUE, MAXVALUE)")
            check("INSERT INTO grid VALUES (1,'zz',20),(2,'w',100),(2,'x',8),(2,'x',9),(9,'a',0)")
            check("INSERT INTO grid VALUES (2,'x',NULL)", '23514')
            check("SELECT tableoid::regclass, * FROM grid")
            check("DROP TABLE grid")
            check("CREATE TABLE folded (tag text) PARTITION BY LIST (lower(tag))")
            check("CREATE TABLE red PARTITION OF folded FOR VALUES IN ('red')")
            check("INSERT INTO folded VALUES ('Green')", '23514')
            check("DROP TABLE folded")
            check("CREATE TABLE parcels (qty int, region text) PARTITION BY RANGE (region, (qty+3))")
            check("SELECT pg_get_partkeydef('parcels'::regclass)")
            check("INSERT INTO parcels VALUES (1,'a')", '23514')
            check("CREATE TABLE east PARTITION OF parcels FOR VALUES FROM ('b',5) TO ('c',MAXVALUE)")
            check("CREATE TABLE west PARTITION OF parcels FOR VALUES FROM ('a',1) TO ('b',5)")
            check("CREATE TABLE extra PARTITION OF parcels FOR VALUES FROM ('b',4) TO ('b',8)", '42P17')
            check("CREATE TABLE empty_range PARTITION OF parcels FOR VALUES FROM ('b',4) TO ('b',4)", '42P17')
            check("INSERT INTO west VALUES (2,'b')", '23514')
            check("INSERT INTO west VALUES (1,NULL)", '23514')
            check("INSERT INTO parcels VALUES (1,'b'), (NULL,'a')", '23514')
            check("INSERT INTO parcels VALUES (2147483647,'a')", '22003')
            check(scan)
            check("INSERT INTO parcels VALUES (2,'b'),(-2,'a'),(1,'b'),(8,'c') RETURNING *")
            check("INSERT INTO west VALUES (200,'a')")
            check("CREATE TABLE fallback PARTITION OF parcels DEFAULT")
            check("INSERT INTO fallback VALUES (0,'a')", '23514')
            check("INSERT INTO parcels VALUES (2,NULL),(NULL,'b'),(7,'d')")
            check("CREATE TABLE more PARTITION OF parcels FOR VALUES FROM ('d',0) TO ('d',20)", '23514')
            check("BEGIN")
            check("INSERT INTO parcels VALUES (42,'b')")
            check("ROLLBACK")
        check(scan)
        check("SELECT relname,pg_get_expr(relpartbound,oid) FROM pg_class "
              "WHERE relname IN ('west','east','fallback') ORDER BY relname")
        if restart:
            check("INSERT INTO west VALUES (2,'b')", '23514')
            check("INSERT INTO parcels VALUES (3,'b'),(5,'z')")
            check(scan)
            check("DROP TABLE fallback")
            check("INSERT INTO parcels VALUES (NULL,'b')", '23514')
            check("DROP TABLE parcels")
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
            print(layout, len(actual), 'range routing observations matched PostgreSQL')
