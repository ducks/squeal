"""Compare format_ctas with PostgreSQL."""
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
        check("""CREATE FUNCTION take_snapshot(target text, parent text)
                 RETURNS void AS $$ BEGIN
                 EXECUTE format('CREATE TABLE %I AS
                   SELECT oid, relname, relkind FROM pg_class WHERE oid IN
                   (SELECT relid FROM pg_partition_tree(''%I''));',target,parent);
                 END $$ LANGUAGE plpgsql""")
        check("SELECT take_snapshot('first table','root_k')")
        check('SELECT relname,relkind FROM "first table" ORDER BY 1')
        check("SELECT take_snapshot('first table','root_k')","42P07")
        check("BEGIN")
        check("SELECT take_snapshot('second_table','readings')")
        check("SELECT relname,relkind FROM second_table ORDER BY 1")
        check("ROLLBACK")
        check("SELECT * FROM second_table","42P01")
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
        print(len(expected), 'format_ctas observations matched PostgreSQL')


if __name__ == '__main__':
    main()
