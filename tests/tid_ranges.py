"""Compare TID range scans and correlated rescans with PostgreSQL."""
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

        check("SET enable_seqscan TO off")
        check("CREATE TABLE numbered (id int, t text)")
        check("CREATE TABLE subset (n int)")
        check("INSERT INTO numbered SELECT i,repeat('y',100) FROM generate_series(1,125) s(i)")
        check("INSERT INTO subset SELECT i FROM generate_series(1,15) s(i)")
        check("DELETE FROM subset WHERE n IN (2,4,7,14)")
        check(r"DELETE FROM numbered WHERE substring(ctid::text FROM ',(\d+)\)')::int > 8")
        check(r"SELECT substring('abacd' FROM 'a([a-z]+)d'), substring('xy' FROM '\d+'), substring('β123' FROM 'β(\d+)')")
        for predicate in ("ctid = '(0,2)'", "'(0,9)' < ctid", "ctid <= '(1,2)'", "ctid > '(0,65535)' AND ctid < '(2,6)'",
                          "ctid >= '(3,1)' AND ctid <= '(2,4)'", "ctid < '(0,0)'", "ctid > '(4294967295,65535)'"):
            sql = "SELECT ctid,id FROM numbered WHERE " + predicate
            check("EXPLAIN (COSTS OFF) " + sql)
            check(sql)
        for predicate in ("s.ctid <= n.ctid", "s.ctid < n.ctid", "s.ctid >= n.ctid", "n.ctid >= s.ctid", "n.ctid < s.ctid"):
            sql = ("SELECT n.ctid,t.c FROM numbered n, LATERAL "
                   "(SELECT count(*) AS c FROM subset s WHERE " + predicate + ") t WHERE n.ctid < '(1,0)'")
            check("EXPLAIN (COSTS OFF) " + sql)
            check(sql)
        check("SELECT ctid FROM numbered WHERE ctid > (SELECT NULL::tid)")
        check("EXPLAIN (COSTS OFF) DECLARE probe SCROLL CURSOR FOR SELECT ctid FROM numbered WHERE ctid < '(1,0)'")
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
        print(len(expected), 'TID range observations matched PostgreSQL')


if __name__ == '__main__':
    main()
