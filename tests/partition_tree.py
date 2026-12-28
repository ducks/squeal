"""Compare partition trees and set operations with PostgreSQL."""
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
            check("CREATE TABLE parent(a int, b int) PARTITION BY range(a)")
            check("CREATE TABLE low PARTITION OF parent FOR VALUES FROM (MINVALUE) TO (10) PARTITION BY list(b)")
            check("CREATE TABLE mid PARTITION OF parent FOR VALUES FROM (10) TO (MAXVALUE)")
            check("CREATE TABLE tip PARTITION OF low FOR VALUES IN (7)")
            check("CREATE TABLE overlap PARTITION OF low FOR VALUES IN (7)", "42P17")
            check("INSERT INTO parent VALUES (1,7),(12,9)")
            check("SELECT * FROM parent ORDER BY a")
            check("SELECT * FROM tip")
            check("INSERT INTO parent VALUES (2,4)", "23514")
            for arg in ["'parent'", "'low'", "'mid'", "'tip'", "NULL", "0", "'pg_class'"]:
                check(f"SELECT * FROM pg_partition_tree({arg})")
                check(f"SELECT pg_partition_root({arg})")
                check(f"SELECT * FROM pg_partition_ancestors({arg})")
            check("SELECT relid, level FROM pg_partition_tree(pg_partition_root('tip')) AS t JOIN pg_class c ON t.relid=c.oid ORDER BY level,relname")
            check("CREATE INDEX parent_idx ON ONLY parent(a)")
            check("CREATE INDEX low_idx ON ONLY low(a)")
            check("CREATE INDEX tip_idx ON tip(a)")
            check("CREATE INDEX mid_idx ON mid(a)")
            check("CREATE INDEX bad_idx ON mid(b)")
            check("ALTER INDEX parent_idx ATTACH PARTITION bad_idx", "42P17")
            check("ALTER INDEX parent_idx ATTACH PARTITION low_idx")
            check("SELECT indisvalid FROM pg_index WHERE indexrelid='parent_idx'::regclass")
            check("ALTER INDEX low_idx ATTACH PARTITION tip_idx")
            check("ALTER INDEX parent_idx ATTACH PARTITION mid_idx")
            check("SELECT indisvalid FROM pg_index WHERE indexrelid='parent_idx'::regclass")
        else:
            check("SELECT * FROM parent ORDER BY a")
            check("SELECT * FROM pg_partition_tree('parent_idx')")
            check("SELECT * FROM pg_partition_tree('low_idx')")
            check("SELECT pg_partition_root('tip_idx')")
            check("SELECT * FROM pg_partition_ancestors('tip_idx')")
            check("CREATE TABLE zero_parent()")
            check("CREATE TABLE zero_child() INHERITS (zero_parent)")
            check("SELECT * FROM pg_partition_tree('zero_parent')")
            check("DROP TABLE zero_parent, zero_child")
            check("DROP TABLE parent")
            check("SELECT * FROM pg_partition_tree('tip')", "42P01")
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
        print(len(expected), 'partition tree observations matched PostgreSQL')


if __name__ == '__main__':
    main()
