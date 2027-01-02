"""Compare reindex_tree with PostgreSQL."""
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
        check("CREATE TABLE empty_part PARTITION OF readings FOR VALUES FROM(9) TO(15) PARTITION BY LIST(y)")
        check("CREATE INDEX root_k ON ONLY readings(k)")
        check("CREATE INDEX part_k ON ONLY part(k)")
        check("ALTER INDEX root_k ATTACH PARTITION part_k")
        check("CREATE INDEX empty_k ON ONLY empty_part(k)")
        check("ALTER INDEX root_k ATTACH PARTITION empty_k")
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
        check("INSERT INTO readings VALUES(6,7)")
        for target in ("INDEX root_k", "TABLE readings"):
            for mode in ("","CONCURRENTLY "):
                check("""CREATE TABLE snapshot AS SELECT oid,relname,relfilenode,relkind
                        FROM pg_class WHERE oid IN (SELECT relid FROM pg_partition_tree('root_k'))""")
                kind,name = target.split()
                check(f"REINDEX {kind} {mode}{name}")
                check("""SELECT b.relname, b.relkind,
                         CASE WHEN a.relfilenode=b.relfilenode THEN 'same' ELSE 'changed' END,
                         CASE WHEN a.oid=b.oid THEN 'retained' ELSE 'replaced' END
                         FROM snapshot b JOIN pg_class a ON a.relname=b.relname ORDER BY 1""")
                check("DROP TABLE snapshot")
                check(tree)
                check(deps)
                check("SELECT * FROM readings")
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
        print(len(expected), 'reindex_tree observations matched PostgreSQL')


if __name__ == '__main__':
    main()
