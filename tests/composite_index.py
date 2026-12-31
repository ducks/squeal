"""Check Boolean composite field expression keys and maintenance through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server, StorageTest
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:4])
            results.append((sql, code, rows(events),
                            [e["command"] for e in events if e["tag"] == "C"]))

        if not restart:
            check("CREATE SCHEMA garden")
            check("CREATE TYPE garden.point_pair AS (x int, y int)")
            check("CREATE TABLE garden.valueset (id int, pair garden.point_pair)")
            check("INSERT INTO garden.valueset VALUES (1, (5,2)::garden.point_pair),"
                  "(2, (-4,2)::garden.point_pair), (3, NULL),"
                  "(4, (NULL,2)::garden.point_pair)")
            check("CREATE INDEX odd ON garden.valueset (((pair).x % 2 = 1))")
            check("CREATE INDEX by_mod ON garden.valueset (((pair).x % (pair).y = 0), id)")
            check("CREATE INDEX bad ON garden.valueset (((pair).z % 2 = 1))", '42703')
            check("ANALYZE garden.valueset")
            check("INSERT INTO garden.valueset VALUES (5, (3,1)::garden.point_pair)")
            check("UPDATE garden.valueset SET pair = (13,3)::garden.point_pair WHERE id = 2")
        check("SELECT attname, atttypid::regtype, attnum FROM pg_attribute "
              "WHERE attrelid = 'garden.by_mod'::regclass AND attnum>0 ORDER BY attnum")
        check("SELECT indclass,indkey,indcollation FROM pg_index "
              "WHERE indexrelid='garden.odd'::regclass")
        check("INSERT INTO garden.valueset VALUES (6,(1,1)::garden.point_pair),"
              "(7,(1,0)::garden.point_pair)", '22012')
        check("UPDATE garden.valueset SET pair=(8,0)::garden.point_pair WHERE id=5", '22012')
        check("SELECT id,(pair).x % (pair).y = 0 FROM garden.valueset ORDER BY id")
        check("SELECT id FROM garden.valueset ORDER BY ((pair).x % (pair).y = 0), id")
        if restart:
            check("DROP INDEX garden.by_mod")
            check("INSERT INTO garden.valueset VALUES (7,(1,0)::garden.point_pair)")
            check("CREATE INDEX bad_div ON garden.valueset (((pair).x % (pair).y = 0))", '22012')
            check("SELECT id,(pair).x % 2 = 1 FROM garden.valueset ORDER BY id")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
            ordered = [int(r[0]) for r in expected[-1][2]]
            expected += observe(pg.port, True)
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
                if not restart and checkpoint == 1:
                    catalog = StorageTest().latest_catalog(root / layout, 'checkpoint')
                    table, = catalog['tables'].values()
                    index = table['ordered_indexes'][1]
                    ids = [table['rows'][i][0]['Integer'] for i in index['positions']]
                    assert ids == ordered, (ids, ordered)
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'composite index observations matched PostgreSQL')
