"""Compare full join conditions with PostgreSQL."""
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

        check("CREATE TEMP TABLE aa(n bigint, id int, dist float8)")
        check("CREATE TEMP TABLE bb(n bigint, id int, dist float8)")
        check("INSERT INTO aa VALUES (1,1,2),(1,2,3),(1,3,NULL),(2,4,6),(NULL,5,1)")
        check("INSERT INTO bb VALUES (1,1,2),(1,1,2),(1,2,5),(1,3,NULL),(3,6,2),(NULL,5,1)")
        for cond in ["a.dist=b.dist", "(a.dist=b.dist OR a.dist IS NULL AND b.dist IS NULL)", "a.id<>b.id"]:
            check("SELECT a.id AS l,b.id AS r FROM aa a FULL JOIN bb b "
                  f"ON a.n=b.n AND a.id=b.id AND {cond} ORDER BY 1,2")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-advisory-') as temp:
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
        print(len(expected), 'full join conditions observations matched PostgreSQL')


if __name__ == '__main__':
    main()
