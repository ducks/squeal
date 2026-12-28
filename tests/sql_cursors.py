"""Compare SQL cursor lifetimes with PostgreSQL."""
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

        check("CREATE TABLE t (a int)")
        check("INSERT INTO t VALUES (1),(2),(3)")
        check("DECLARE c CURSOR FOR SELECT * FROM t", "25P01")
        check("BEGIN")
        check("DECLARE sc SCROLL CURSOR FOR SELECT * FROM t ORDER BY a")
        for command in ("FETCH PRIOR", "FETCH FIRST", "FETCH LAST", "FETCH PRIOR",
                        "FETCH NEXT", "FETCH NEXT", "FETCH PRIOR", "FETCH FIRST",
                        "MOVE BACKWARD ALL", "MOVE FORWARD ALL", "FETCH BACKWARD 1"):
            check(f"{command} sc")
        check("CLOSE sc")
        for i in range(15):
            check(f"DECLARE c{i} CURSOR FOR SELECT * FROM t ORDER BY a")
        for operation in ["MOVE FORWARD ALL", "MOVE BACKWARD 10000", "MOVE BACKWARD ALL",
                          "FETCH 2", "FETCH BACKWARD 1", "MOVE FORWARD 2", "FETCH ALL",
                          "FETCH BACKWARD ALL", "MOVE 1", "FETCH NEXT", "MOVE BACKWARD ALL"]:
            check(f"{operation} FROM c2")
        check("INSERT INTO t VALUES (4)")
        check("FETCH NEXT FROM c0")
        check("SAVEPOINT here")
        check("DECLARE other CURSOR FOR SELECT * FROM t")
        check("FETCH 1 FROM c0")
        check("CLOSE c1")
        check("ROLLBACK TO here")
        check("FETCH ALL IN c0")
        check("FETCH ALL IN c0")
        for name in ['other', 'c1']:
            check(f"FETCH ALL FROM {name}", "34000")
            check("ROLLBACK TO here")
        for i in range(2,15):
            check(f"FETCH ALL IN c{i}")
            check(f"CLOSE c{i}")
        check("END")
        check("FETCH ALL IN c0", "34000")
        check("BEGIN")
        check("DECLARE c CURSOR FOR SELECT * FROM t")
        check("DECLARE c CURSOR FOR SELECT * FROM t", "42P03")
        check("ROLLBACK")
        check("CLOSE c", "34000")
        check("CLOSE ALL")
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
        print(len(expected), 'SQL cursor observations matched PostgreSQL')


if __name__ == '__main__':
    main()
