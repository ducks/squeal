"""Compare partition storage options and recursively created indexes."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, recovered=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not recovered:
            check("CREATE SCHEMA estimates")
            check("CREATE TABLE hp (i int) PARTITION BY HASH(i)")
            check("CREATE TABLE hp0 PARTITION OF hp FOR VALUES WITH (MODULUS 2, REMAINDER 0) WITH (autovacuum_enabled=false)")
            check("CREATE TABLE estimates.root(i int) PARTITION BY RANGE(i)")
            check("CREATE TABLE bad PARTITION OF estimates.root FOR VALUES FROM (0) TO (10) WITH (fillfactor=1)", "22023")
            check("SELECT count(*) FROM pg_class WHERE relname='bad'")
            check("CREATE TABLE estimates.leaf PARTITION OF estimates.root FOR VALUES FROM (0) TO (10) WITH (autovacuum_enabled=false)")
            check("CREATE INDEX root_i ON estimates.root(i)")
            check("ANALYZE estimates.root")
            check("CREATE TABLE parent(i int) PARTITION BY RANGE(i)")
            check("CREATE TABLE first_child PARTITION OF parent FOR VALUES FROM (0) TO (5) WITH (fillfactor=80)")
            check("CREATE TABLE nested PARTITION OF parent FOR VALUES FROM (5) TO (10) PARTITION BY LIST(i)")
            check("CREATE TABLE leaf PARTITION OF nested FOR VALUES IN (6) WITH (autovacuum_enabled=false)")
            check("CREATE TABLE other_child PARTITION OF parent DEFAULT WITH (fillfactor=70)")
            check("INSERT INTO parent VALUES (3),(1),(6),(11)")
            check("CREATE INDEX reused ON first_child(i)")
            check("BEGIN")
            check("CREATE INDEX discarded ON parent(i)")
            check("ROLLBACK")
            check("SELECT count(*) FROM pg_class WHERE relname='leaf_i_idx'")
            check("CREATE INDEX parent_idx ON parent(i)")
            check("INSERT INTO parent VALUES (2),(6),(17)")
        for name in ['estimates.leaf', 'estimates.root', 'estimates.root_i',
                     'estimates.leaf_i_idx', 'first_child', 'leaf', 'other_child', 'hp0']:
            check("SELECT relname, relkind, reloptions, relispartition FROM pg_class "
                  f"WHERE oid='{name}'::regclass")
        check("SELECT relpages FROM pg_class WHERE oid='estimates.root'::regclass")
        check("SELECT * FROM pg_partition_tree('parent_idx') ORDER BY level, relid::text")
        check("SELECT pg_partition_root('leaf_i_idx')")
        check("SELECT indisvalid FROM pg_index WHERE indexrelid='parent_idx'::regclass")
        check("SELECT i FROM parent ORDER BY i")
        check("SELECT i FROM leaf WHERE i=6")
        if recovered:
            check("DROP TABLE parent")
            check("DROP TABLE estimates.root")
            check("SELECT count(*) FROM pg_class WHERE relname='leaf_i_idx'")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-partition-lookup-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, recovered=True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual += observe(server.port, recovered=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'partition options and index observations matched PostgreSQL')


if __name__ == '__main__':
    main()
