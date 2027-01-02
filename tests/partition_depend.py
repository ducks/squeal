"""Compare partition_depend with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE readings(k int, y int) PARTITION BY RANGE(k)")
        check("CREATE TABLE part PARTITION OF readings FOR VALUES FROM(5) TO(9) PARTITION BY LIST(y)")
        check("CREATE TABLE leaf PARTITION OF part FOR VALUES IN(7)")
        check("CREATE INDEX root_k ON ONLY readings(k)")
        check("CREATE INDEX part_k ON ONLY part(k)")
        check("ALTER INDEX root_k ATTACH PARTITION part_k")
        check("CREATE INDEX leaf_k ON ONLY leaf(k)")
        check("ALTER INDEX part_k ATTACH PARTITION leaf_k")
        tree = "SELECT relid,parentrelid,level FROM pg_partition_tree('root_k') ORDER BY relid,level"
        deps = """SELECT pg_describe_object(classid,objid,objsubid) AS owner_obj,
                 pg_describe_object(refclassid,refobjid,refobjsubid) AS parent_obj,
                 deptype FROM pg_depend WHERE classid='pg_class'::regclass AND
                 objid IN ('readings'::regclass,'part'::regclass,'leaf'::regclass,
                 'root_k'::regclass,'part_k'::regclass,'leaf_k'::regclass) ORDER BY 1,2"""
        check(tree)
        check(deps)
        check("REINDEX INDEX CONCURRENTLY leaf_k")
        check(deps)
        check("REINDEX TABLE CONCURRENTLY leaf")
        check(deps)
        check(tree)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'partition_depend observations matched PostgreSQL')


if __name__ == '__main__':
    main()
