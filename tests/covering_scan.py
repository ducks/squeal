"""Compare covered composite probes with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            check("CREATE TABLE pairs (a int,b int,p int,CONSTRAINT cover PRIMARY KEY (a,b) INCLUDE (p))")
            check("INSERT INTO pairs SELECT x, x*2, NULL FROM generate_series(1,30) AS x")
            check("CREATE TABLE aliases (id int, label name, v float)")
            check("CREATE INDEX by_name ON aliases(label,id) INCLUDE(v)")
            check("INSERT INTO aliases VALUES(2,'two',2.0),(2,'two',3.0),(2,NULL,NULL),(1,'two',4.0)")
        check("VACUUM aliases")
        check("SET enable_seqscan = off")
        probe = "SELECT label,id,v FROM aliases WHERE label='two' AND id=2"
        check("EXPLAIN (COSTS OFF) " + probe)
        check(probe + " ORDER BY v")
        for op in ['<','<=','>','>=']:
            check(f"SELECT a,b,p FROM pairs WHERE (a,b,p) {op} (4,8,2) ORDER BY a,b LIMIT 10")
        check("SELECT * FROM pairs WHERE (a,b,p) < (4,8,2) LIMIT 1")
        if not restart:
            check("UPDATE pairs SET p=1 WHERE a=4")
            check("INSERT INTO pairs VALUES (3,-1,0)")
            check("SELECT * FROM pairs WHERE (a,b,p) < (4,8,2) ORDER BY a,b LIMIT 10")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-covering-scan-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'covering scan observations matched PostgreSQL')


if __name__ == '__main__':
    main()
