"""Compare catalog partition constraint deparsing with PostgreSQL."""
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
                       if e['tag'] == 'E' and code in ('0A000', '23514')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        def definition(name):
            check(f"SELECT pg_catalog.pg_get_partition_constraintdef('{name}'::regclass)")

        if not restart:
            check("SELECT pg_get_partition_constraintdef(NULL),pg_get_partition_constraintdef(0),"
                  "pg_get_partition_constraintdef('pg_class'::regclass)")
            check("CREATE TABLE lanes (a int, b text) PARTITION BY LIST (a)")
            check("CREATE TABLE catchall PARTITION OF lanes DEFAULT")
            definition("lanes")
            definition("catchall")
            check("CREATE TABLE fast PARTITION OF lanes FOR VALUES IN (3)")
            definition("catchall")
            check("CREATE TABLE slow PARTITION OF lanes FOR VALUES IN (1)")
            check("CREATE TABLE tagged (tag text, n int) PARTITION BY LIST (lower(tag))")
            check("CREATE TABLE tinted PARTITION OF tagged FOR VALUES IN ('red','can''t','blue',NULL) "
                  "PARTITION BY RANGE (n)")
            check("CREATE TABLE vivid PARTITION OF tinted FOR VALUES FROM (-5) TO (10)")
            check("CREATE TABLE faded PARTITION OF tinted FOR VALUES FROM (10) TO (MAXVALUE)")
            check("CREATE TABLE plain PARTITION OF tinted DEFAULT")
            check("CREATE TABLE other PARTITION OF tagged DEFAULT")
            check("CREATE TABLE buckets (n int) PARTITION BY LIST ((n % 2))")
            check("CREATE TABLE even_bucket PARTITION OF buckets FOR VALUES IN (0)")
            check("CREATE TABLE odd_bucket PARTITION OF buckets DEFAULT")
            check("CREATE TABLE grid (a int, b text, c int) PARTITION BY RANGE (a,b,(c+2))")
            check("CREATE TABLE upper_grid PARTITION OF grid FOR VALUES FROM (2,'a',1) TO (4,'b',5)")
            check("CREATE TABLE lower_grid PARTITION OF grid FOR VALUES FROM (1,'a',2) TO (1,'c',3)")
            check("CREATE TABLE edge_grid PARTITION OF grid FOR VALUES FROM (5,MINVALUE,MINVALUE) "
                  "TO (6,MAXVALUE,MAXVALUE)")
            check("CREATE TABLE gaps PARTITION OF grid DEFAULT")
            check("CREATE TABLE shards (a int, b text) PARTITION BY HASH (a,b)")
            check("CREATE TABLE shard3 PARTITION OF shards FOR VALUES WITH (MODULUS 4, REMAINDER 3)")
            check("CREATE TABLE windows (v smallint) PARTITION BY RANGE (v)")
            check("CREATE TABLE open_window PARTITION OF windows FOR VALUES FROM (MINVALUE) TO (5)")
            check("CREATE TABLE blank PARTITION OF windows DEFAULT")
        for name in ("catchall", "fast", "slow", "tinted", "other", "plain", "vivid", "faded",
                     "even_bucket", "odd_bucket", "upper_grid", "lower_grid", "edge_grid", "gaps",
                     "open_window", "blank"):
            definition(name)
        check("SELECT relname,pg_get_partition_constraintdef(oid) FROM pg_class "
              "WHERE relname IN ('lanes','slow','fast','catchall') ORDER BY relname")
        # Relation identities differ between engines. Verify the complete hash
        # expression independently against the actual parent OID on each server.
        oid = rows(query(client, "SELECT oid FROM pg_class WHERE relname='shards'"))[0][0]
        actual = rows(query(client, "SELECT pg_get_partition_constraintdef('shard3'::regclass)"))
        assert actual == [[f"satisfies_hash_partition('{oid}'::oid, 4, 3, a, b)"]], actual
        if restart:
            check("DROP TABLE slow, fast")
            definition("catchall")
            check("DROP TABLE lanes, tagged, buckets, grid, shards, windows")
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
            print(layout, len(actual), 'partition constraint observations matched PostgreSQL')
