"""Compare format_query with PostgreSQL."""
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
        check("""CREATE FUNCTION compare_snapshot(target text)
                 RETURNS TABLE (relname name, relkind "char", state text)
                 AS $$ BEGIN RETURN QUERY EXECUTE format('SELECT p.relname,p.relkind,
                   CASE WHEN n.oid=p.oid THEN ''old'' ELSE ''new'' END
                   FROM %I p JOIN pg_class n ON p.relname=n.relname ORDER BY 1;', target);
                 END $$ LANGUAGE plpgsql""")
        check("SELECT take_snapshot('first table','root_k')")
        check("SELECT * FROM compare_snapshot('first table')")
        check("REINDEX INDEX CONCURRENTLY leaf_k")
        check("SELECT * FROM compare_snapshot('first table')")
        check("SELECT take_snapshot('table_tree','readings')")
        check("SELECT * FROM compare_snapshot('table_tree')")
        check("DROP FUNCTION compare_snapshot")
        check("DROP FUNCTION take_snapshot")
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
        print(len(expected), 'format_query observations matched PostgreSQL')


if __name__ == '__main__':
    main()
