"""Compare physical row identity and wildcard projection through full joins with PostgreSQL."""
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag']=='C'], code))

        check("CREATE TABLE truncprim (a int PRIMARY KEY)")
        check("CREATE TABLE truncpart (a int) PARTITION BY RANGE (a)")
        check("CREATE TABLE low_part PARTITION OF truncpart FOR VALUES FROM (0) TO (100)")
        check("CREATE TABLE high_part PARTITION OF truncpart FOR VALUES FROM (100) TO (200)")
        join = " FROM truncprim pk FULL JOIN truncpart fk USING (a)"
        identity = "SELECT pk.tableoid::regclass, pk.a, fk.tableoid::regclass, fk.a" + join + " ORDER BY 2,4"
        check(identity)
        check("INSERT INTO truncprim VALUES (1),(2),(100)")
        check("INSERT INTO truncpart VALUES (1),(1),(100),(150)")
        check(identity)
        check("SELECT *" + join + " ORDER BY 1")
        check("SELECT pk.*, fk.*" + join + " ORDER BY 1,2")
        check("TRUNCATE truncpart")
        check(identity)
        check("TRUNCATE truncprim")
        check(identity)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-join-tableoid-') as temp:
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
        print(len(expected), 'full join observations matched PostgreSQL')


if __name__ == '__main__':
    main()
