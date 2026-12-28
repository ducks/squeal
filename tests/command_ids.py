"""Compare temporary command headers, rollback and locking reads with PostgreSQL."""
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

        check("SELECT '12'::cid, cidin('45'), '{0,2}'::cid[]")
        check("CREATE TEMP TABLE inventory (n int)")
        check("BEGIN")
        for _ in range(4):
            check("INSERT INTO inventory SELECT 9 LIMIT 0")
        check("INSERT INTO inventory VALUES(12),(13)")
        check("INSERT INTO inventory VALUES(18)")
        check("SELECT ctid,cmin,n FROM inventory")
        check("SAVEPOINT section")
        check("UPDATE inventory SET n=n+2")
        check("SELECT ctid,cmin,n FROM inventory")
        check("ROLLBACK TO section")
        check("SELECT ctid,cmin,* FROM inventory")
        check("COMMIT")
        check("SELECT ctid,cmin,* FROM inventory")
        check("BEGIN")
        check("INSERT INTO inventory VALUES (23)")
        check("DECLARE history CURSOR FOR SELECT ctid,cmin,n FROM inventory")
        check("DELETE FROM inventory")
        check("FETCH ALL FROM history")
        check("ROLLBACK")
        check("SELECT ctid,cmin,n FROM inventory")
        check("BEGIN")
        check("INSERT INTO inventory VALUES (24)")
        check("SELECT ctid,cmin,n FROM inventory FOR UPDATE")
        check("SAVEPOINT again")
        check("UPDATE inventory SET n=0")
        check("SELECT ctid,cmin,n FROM inventory")
        check("ROLLBACK TO SAVEPOINT again")
        check("SELECT ctid,cmin,* FROM inventory")
        check("COMMIT")
        check("CREATE TABLE IF NOT EXISTS balance (id int PRIMARY KEY,amount numeric)")
        check("CREATE TABLE IF NOT EXISTS balance (id int)")
        check("INSERT INTO balance VALUES(24,10)")
        check("BEGIN")
        check("SELECT * FROM balance WHERE id=24 FOR UPDATE")
        check("UPDATE balance SET amount=amount+30 WHERE id=24")
        check("SAVEPOINT adjust")
        check("UPDATE balance SET amount=amount-9 WHERE id=24")
        check("ROLLBACK TO adjust")
        check("SELECT * FROM balance WHERE id=24 FOR UPDATE")
        check("ROLLBACK")
        check("DROP TABLE balance")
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
        print(len(expected), 'command ID observations matched PostgreSQL')


if __name__ == '__main__':
    main()
