"""Compare Positioned updates with PostgreSQL."""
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


        check("CREATE TABLE cargo (n integer)")
        check("CREATE TABLE unloaded (n integer)")
        check("INSERT INTO cargo VALUES (4),(6),(8)")
        check("INSERT INTO unloaded VALUES (2)")
        check("BEGIN")
        check("DECLARE moving CURSOR FOR SELECT ctid,* FROM cargo WHERE n>4")
        check("SAVEPOINT parked")
        check("UPDATE cargo SET n=0 WHERE CURRENT OF moving", "24000")
        check("ROLLBACK TO parked")
        check("FETCH NEXT FROM moving")
        check("UPDATE cargo SET n=n+5 WHERE CURRENT OF moving RETURNING *")
        check("FETCH NEXT FROM moving")
        analyze = "EXPLAIN (ANALYZE, TIMING OFF, COSTS OFF, BUFFERS OFF, SUMMARY OFF) "
        check(analyze+"UPDATE cargo SET n=-n WHERE CURRENT OF moving RETURNING n")
        check("SELECT ctid,* FROM cargo")
        check("FETCH NEXT FROM moving")
        check("UPDATE cargo SET n=0 WHERE CURRENT OF moving", "24000")
        check("ROLLBACK")
        check("SELECT ctid,* FROM cargo")
        check("BEGIN")
        check("DECLARE moving CURSOR FOR SELECT ctid,n FROM cargo")
        check("FETCH NEXT FROM moving")
        check("UPDATE unloaded SET n=1 WHERE CURRENT OF moving", "24000")
        check("ROLLBACK")
        check("SELECT * FROM unloaded")
        check("BEGIN")
        check("UPDATE cargo SET n=1 WHERE CURRENT OF missing", "34000")
        check("ROLLBACK")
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
        print(len(expected), 'positioned update observations matched PostgreSQL')


if __name__ == '__main__':
    main()
