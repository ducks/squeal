"""Compare TID equality joins with PostgreSQL."""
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
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag']=='C'], code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)


        check("CREATE TABLE litems (n int)")
        check("CREATE TABLE ritems (n int)")
        check("INSERT INTO litems VALUES (9),(10),(11)")
        check("INSERT INTO ritems VALUES (7),(8)")
        check("SHOW enable_hashjoin")
        check("SET enable_hashjoin = off")
        for join in ("JOIN", "LEFT JOIN"):
            sql = ("SELECT a.ctid, a.*, b.ctid, b.* FROM litems a " + join +
                   " ritems b ON a.ctid=b.ctid WHERE a.n=11")
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("RESET enable_hashjoin")
        check("CREATE TABLE many (n int)")
        check("INSERT INTO many SELECT i FROM generate_series(1,5000) g(i)")
        for setting in ("on", "off"):
            check("SET enable_hashjoin="+setting)
            check("SELECT count(*) FROM many a JOIN many b ON a.ctid=b.ctid WHERE b.n=4999")
            check("SELECT count(*) FROM litems a LEFT JOIN ritems b ON a.ctid=b.ctid")
            check("SELECT a.n,b.n FROM litems a JOIN ritems b ON a.ctid=b.ctid WHERE a.n=10")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-cursors-') as temp:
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
        print(len(expected), 'TID join observations matched PostgreSQL')


if __name__ == '__main__':
    main()
