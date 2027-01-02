"""Compare cluster_ties with PostgreSQL."""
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

        check("CREATE TEMP TABLE samples(i int,n int)")
        check("INSERT INTO samples SELECT i,i%7 FROM generate_series(1,150) i")
        check("INSERT INTO samples VALUES (151,NULL),(152,NULL),(153,NULL)")
        check("CREATE INDEX tie_idx ON samples(n)")
        check("BEGIN")
        check("SET LOCAL enable_indexscan=off")
        check("CLUSTER samples USING tie_idx")
        check("SELECT i,n FROM samples ORDER BY ctid")
        check("ROLLBACK")
        check("SELECT i,n FROM samples ORDER BY ctid LIMIT 6")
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
        print(len(expected), 'cluster_ties observations matched PostgreSQL')


if __name__ == '__main__':
    main()
