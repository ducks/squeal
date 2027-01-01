"""Compare nested scalar partition routing and constraints with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server, StorageTest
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
            check("CREATE TABLE parcels (area text, day_no int, value_no int) "
                  "PARTITION BY LIST (lower(area))")
            check("CREATE TABLE north PARTITION OF parcels FOR VALUES IN ('north') "
                  "PARTITION BY RANGE (day_no)")
            check("CREATE TABLE late PARTITION OF north FOR VALUES FROM (10) TO (20) "
                  "PARTITION BY RANGE (value_no)")
            check("CREATE TABLE early PARTITION OF north FOR VALUES FROM (1) TO (10)")
            check("CREATE TABLE larger PARTITION OF late FOR VALUES FROM (5) TO (10)")
            check("CREATE TABLE smaller PARTITION OF late FOR VALUES FROM (1) TO (5)")
            check("INSERT INTO parcels VALUES ('north',2,0), ('NORTH',10,10)", '23514')
            check(scan)
            check("INSERT INTO parcels VALUES ('north',10,5), ('North',1,3), ('NORTH',19,4)")
            check("INSERT INTO late VALUES ('south',11,2)", '23514')
            check("INSERT INTO smaller VALUES ('south',12,1)", '23514')
            check("INSERT INTO smaller VALUES ('North',9,1)", '23514')
            check("INSERT INTO smaller VALUES ('North',19,5)", '23514')
            check("INSERT INTO smaller VALUES ('North',10,1)")
            check("INSERT INTO late VALUES ('North',15,8)")
            check("INSERT INTO north VALUES ('North',15,NULL)", '23514')
            check("CREATE TABLE spare PARTITION OF north DEFAULT PARTITION BY LIST (value_no)")
            check("CREATE TABLE backup PARTITION OF spare DEFAULT")
            check("CREATE TABLE special PARTITION OF spare FOR VALUES IN (1)")
            check("INSERT INTO parcels VALUES ('North',21,1), ('north',NULL,NULL)")
            check("INSERT INTO backup VALUES ('north',NULL,1)", '23514')
            check("INSERT INTO backup VALUES ('North',5,9)", '23514')
            check("INSERT INTO special VALUES (NULL,21,1)", '23514')
            check("CREATE TABLE overlap PARTITION OF north FOR VALUES FROM (20) TO (24)", '23514')
            check("BEGIN")
            check("TRUNCATE late")
            check(scan)
            check("ROLLBACK")
        check(scan)
        check("SELECT tableoid::regclass, * FROM north")
        check("SELECT * FROM pg_partition_ancestors('smaller')")
        check("SELECT pg_partition_root('smaller')")
        if restart:
            check("INSERT INTO smaller VALUES ('south',11,3)", '23514')
            check("INSERT INTO larger VALUES ('North',20,8)", '23514')
            check("INSERT INTO parcels VALUES ('North',12,9),('North',22,2)")
            check(scan)
            check("DROP TABLE late")
            check(scan)
    if restart:
        # PostgreSQL may still have a cached default descendant constraint
        # on the connection that dropped its ancestor's sibling.
        with closing(NamedClient(port)) as client:
            check("INSERT INTO parcels VALUES ('North',12,9)")
            check(scan)
            check("DROP TABLE parcels")
    return results


def check_depth_and_recovery(root):
    # A native resource limit and a deliberately damaged checkpoint are
    # separate from the reference observations.
    store = root / "limits"
    server = Server(store, root, layout="append", checkpoint=1)
    try:
        with closing(NamedClient(server.port)) as client:
            def check(sql, code=None):
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)

            check("CREATE TABLE level0(a int, b int) PARTITION BY RANGE(a)")
            for depth in range(1, 8):
                check(f"CREATE TABLE level{depth} PARTITION OF level{depth-1} "
                      "FOR VALUES FROM (1) TO (10) PARTITION BY RANGE(b)")
            check("CREATE TABLE too_deep PARTITION OF level7 FOR VALUES FROM (1) TO (10) "
                  "PARTITION BY RANGE(b)", "54000")
            check("CREATE TABLE tip PARTITION OF level7 FOR VALUES FROM (1) TO (10)")
            check("INSERT INTO level0 VALUES (1,2)")
            check("INSERT INTO tip VALUES (10,2)", "23514")
    finally:
        server.kill()

    def violate_root(catalog):
        catalog["tables"]["tip"]["rows"][0][0] = {"Integer": 10}

    records = StorageTest()
    records.rewrite_catalog_records(store, "checkpoint", violate_root)
    records.fails_startup(store, "invalid range partition")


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
            print(layout, len(actual), 'nested partition observations matched PostgreSQL')
        check_depth_and_recovery(root)
