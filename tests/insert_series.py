"""Compare set-returning INSERT targets with PostgreSQL."""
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

        scan = "SELECT * FROM ticks ORDER BY n"
        if not restart:
            check("CREATE TABLE ticks (n int PRIMARY KEY, tag text DEFAULT 'tick')")
            check("INSERT INTO ticks VALUES (generate_series(1,3)) RETURNING *")
            check("INSERT INTO ticks (tag,n) VALUES ('back',generate_series(9,5,-2)) RETURNING n")
            check("INSERT INTO ticks VALUES (generate_series(4,3))")
            check("INSERT INTO ticks VALUES (generate_series(4,NULL))")
            check("INSERT INTO ticks VALUES (generate_series(4,7,0))", "22023")
            check("INSERT INTO ticks VALUES (generate_series(4,6))", "23505")
            check(scan)
            check("INSERT INTO ticks VALUES (generate_series(4,6)) ON CONFLICT DO NOTHING")
            check("INSERT INTO ticks VALUES (generate_series(11,12)),(13)", "0A000")
            check("VALUES (generate_series(11,12))", "0A000")
            check("UPDATE ticks SET n=generate_series(11,12)", "0A000")
            check("INSERT INTO ticks VALUES (13) RETURNING generate_series(1,2)", "0A000")
            check("INSERT INTO ticks VALUES (unnest(ARRAY[14,15]), 'array')")
            check("INSERT INTO ticks VALUES (generate_series(16,17),generate_series)", "42703")
            check("CREATE TABLE labels (s text)")
            check("INSERT INTO labels VALUES (regexp_split_to_table('abc,def,ghi',',')) RETURNING *")
            check("CREATE TABLE words (s text[])")
            check("INSERT INTO words VALUES (regexp_matches('a bb c', '[a-z]+', 'g')) RETURNING *")
            check("CREATE TABLE fractions (n numeric)")
            check("INSERT INTO fractions VALUES (generate_series(1.5,2.5,0.5)) RETURNING *")
            check("CREATE TABLE shards (a int) PARTITION BY HASH(a)")
            for remainder in (1, 0):
                check(f"CREATE TABLE shard{remainder} PARTITION OF shards "
                      f"FOR VALUES WITH (MODULUS 2, REMAINDER {remainder})")
            check("INSERT INTO shards VALUES (generate_series(-3,7))")
            check("BEGIN")
            check("INSERT INTO ticks VALUES (generate_series(30,33))")
            check(scan)
            check("ROLLBACK")
        check(scan)
        check("SELECT tableoid::regclass, * FROM shards ORDER BY a")
        if restart:
            check("INSERT INTO ticks VALUES (generate_series(50,55))")
            check(scan)
            check("DROP TABLE ticks, labels, words, shards, fractions")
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
            print(layout, len(actual), 'set-returning INSERT observations matched PostgreSQL')
