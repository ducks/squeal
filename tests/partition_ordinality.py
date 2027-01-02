"""Compare partition_ordinality with PostgreSQL."""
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

        check("CREATE TABLE root (k int) PARTITION BY RANGE(k)")
        check("CREATE TABLE branch PARTITION OF root FOR VALUES FROM (0) TO (10)")
        check("SELECT * FROM pg_partition_ancestors('branch') WITH ORDINALITY")
        check("SELECT r, depth FROM pg_partition_tree('root') WITH ORDINALITY AS a(r,p,leaf,d,depth)")
        check("SELECT c.relname,(SELECT a.r FROM pg_partition_ancestors(c.oid) WITH ORDINALITY a(r,d) ORDER BY a.d LIMIT 1) FROM pg_class c WHERE c.relname = 'branch'")
        check("SELECT c.relname,CASE WHEN c.relname='branch' THEN (SELECT b.oid::regclass FROM pg_class b, pg_partition_ancestors(c.oid) WITH ORDINALITY a(r,d) WHERE b.oid=a.r AND b.relname=c.relname ORDER BY a.d LIMIT 1) END AS parent FROM pg_class c WHERE c.relname = 'branch'")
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
        print(len(expected), 'partition_ordinality observations matched PostgreSQL')


if __name__ == '__main__':
    main()
