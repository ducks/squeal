"""Compare starts_with with PostgreSQL."""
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

        check("SELECT starts_with('xa','x'), starts_with('αβ','α'), starts_with('a',NULL)")
        check("CREATE TABLE tags(t text)")
        check("INSERT INTO tags VALUES ('Az'),('Azz'),('Worth'),('Worth'),('Worth Ave'),('ñ'),(''),(NULL)")
        check("CREATE INDEX radix_idx ON tags USING spgist(t)")
        check("SET enable_seqscan=off")
        for bitmap in (False, True):
            check(f"SET enable_indexscan = {not bitmap}")
            check(f"SET enable_bitmapscan = {bitmap}")
            sql = "SELECT count(*) FROM tags WHERE starts_with(t,'Worth')"
            check(sql)
            check("EXPLAIN (COSTS OFF) " + sql)
            check("SELECT count(*) FROM tags WHERE starts_with(t,'')")
        check("SELECT starts_with(t,t) FROM tags ORDER BY t")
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
        print(len(expected), 'starts_with observations matched PostgreSQL')


if __name__ == '__main__':
    main()
