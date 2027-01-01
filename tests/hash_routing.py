"""Compare hash partition routing and constraints with PostgreSQL."""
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

        scan = "SELECT tableoid::regclass, * FROM slots"
        if not restart:
            check("CREATE TABLE slots (n int, s text, id int) PARTITION BY HASH (s,n)")
            check("INSERT INTO slots VALUES (5, 'abc', 1)", "23514")
            check("CREATE TABLE slot3 PARTITION OF slots FOR VALUES WITH (MODULUS 4, REMAINDER 3)")
            check("INSERT INTO slots VALUES (NULL, NULL, 1)", "23514")
            for remainder in (2, 0, 1):
                check(f"CREATE TABLE slot{remainder} PARTITION OF slots "
                      f"FOR VALUES WITH (MODULUS 4, REMAINDER {remainder})")
            check("INSERT INTO slots VALUES (NULL,NULL,1),(NULL,'',2),(0,NULL,3),(0,'abc',4),"
                  "(-21,'é',5),(2147483647,'twelve chars',6),(-2147483648,'abcdefghijklm',7)")
            check("INSERT INTO slot0 VALUES (NULL,NULL,8)")
            check("INSERT INTO slot3 VALUES (NULL,NULL,9)", "23514")
            check("CREATE FUNCTION add_seed(key_no int, seed bigint) RETURNS bigint "
                  "AS $$ SELECT key_no + seed $$ LANGUAGE SQL IMMUTABLE STRICT")
            check("CREATE OPERATOR CLASS plus_seed_ops FOR TYPE int USING hash AS "
                  "OPERATOR 1 =, FUNCTION 2 add_seed(int,bigint)")
            check("CREATE TABLE stripes (tag text, k int) PARTITION BY HASH (k plus_seed_ops)")
            check("CREATE TABLE left_side PARTITION OF stripes FOR VALUES WITH (MODULUS 2, REMAINDER 0)")
            check("INSERT INTO stripes VALUES ('first',2), ('second',3)", "23514")
            check("SELECT * FROM stripes")
            check("CREATE TABLE right_side PARTITION OF stripes FOR VALUES WITH (MODULUS 2, REMAINDER 1)")
            check("INSERT INTO stripes VALUES ('a',4),('b',3),('c',NULL),('d',-5) RETURNING *")
            check("INSERT INTO left_side VALUES ('e',-2)")
            check("INSERT INTO right_side VALUES ('f',5),('g',8)", "23514")
            check("CREATE FUNCTION text_seed(word text, seed bigint) RETURNS bigint "
                  "AS $$ SELECT length(coalesce(word,''))::bigint $$ LANGUAGE SQL IMMUTABLE STRICT")
            check("CREATE OPERATOR CLASS size_ops FOR TYPE text USING hash AS "
                  "OPERATOR 1 =, FUNCTION 2 text_seed(text,bigint)")
            check("CREATE TABLE sized (t text PRIMARY KEY) PARTITION BY HASH (t size_ops)")
            check("CREATE TABLE short_words PARTITION OF sized FOR VALUES WITH (MODULUS 2, REMAINDER 0)")
            check("CREATE TABLE long_words PARTITION OF sized FOR VALUES WITH (MODULUS 2, REMAINDER 1)")
            check("INSERT INTO sized VALUES ('a'),('bc'),('déf')")
            check("INSERT INTO sized VALUES ('x'), ('a')", "23505")
            check("BEGIN")
            check("TRUNCATE slots")
            check(scan)
            check("ROLLBACK")
        check(scan)
        check("SELECT tableoid::regclass,* FROM stripes")
        check("SELECT tableoid::regclass,* FROM sized ORDER BY t")
        if restart:
            check("INSERT INTO right_side VALUES ('x',4)", "23514")
            check("INSERT INTO stripes VALUES ('y',9)")
            check("SELECT * FROM right_side")
            check("DROP TABLE slot0")
            check("INSERT INTO slots VALUES (NULL,NULL,10)", "23514")
            check(scan)
            check("DROP TABLE slots, stripes, sized")
    return results


def check_recovery(root):
    store = root / "damaged"
    server = Server(store, root, layout="append", checkpoint=1)
    try:
        with closing(NamedClient(server.port)) as client:
            for sql in ("CREATE FUNCTION unstable(a int, seed bigint) RETURNS bigint "
                        "AS $$ SELECT a + seed $$ LANGUAGE SQL VOLATILE",
                        "CREATE OPERATOR CLASS unsafe_ops FOR TYPE int USING hash AS "
                        "OPERATOR 1 =, FUNCTION 2 unstable(int,bigint)",
                        "CREATE TABLE unusable (a int) PARTITION BY HASH (a unsafe_ops)",
                        "CREATE TABLE unusable0 PARTITION OF unusable FOR VALUES WITH (MODULUS 1, REMAINDER 0)",
                        "CREATE TABLE shards (a int) PARTITION BY HASH(a)",
                        "CREATE TABLE shard0 PARTITION OF shards FOR VALUES WITH (MODULUS 2, REMAINDER 0)",
                        "INSERT INTO shards VALUES (NULL)"):
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
            events = query(client, "INSERT INTO unusable VALUES (3)")
            assert error_code(events) == "0A000", events
    finally:
        server.kill()

    def change_remainder(catalog):
        catalog["partitions"]["children"]["shard0"][2] = 1

    records = StorageTest()
    records.rewrite_catalog_records(store, "checkpoint", change_remainder)
    records.fails_startup(store, "row violates hash partition constraint")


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
            print(layout, len(actual), 'hash routing observations matched PostgreSQL')
        check_recovery(root)
