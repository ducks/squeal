"""Compare constant VALUES expressions and catalog self-joins with PostgreSQL."""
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

        check("SELECT left(a,10), b FROM (VALUES(repeat('a',512 * 1024),1),"
              "(repeat('b',512),2)) v(a,b) ORDER BY v.a DESC")
        check("SELECT a,b FROM (VALUES (2*3, lower('XL')), (4+5, NULL)) v(a,b) ORDER BY a")
        check("SELECT * FROM (VALUES (1/0)) v", "22012")
        check("WITH c AS (SELECT * FROM pg_catalog.pg_class) "
              "SELECT c1.relname, c2.relname FROM c c1,c c2 "
              "WHERE c1.oid=c2.oid AND c2.relname='pg_class'")
        check("WITH c AS (SELECT * FROM pg_config) "
              "SELECT count(*) FROM c a,c b WHERE a.name=b.name AND a.name='VERSION'")
        check("SELECT count(*) FILTER (WHERE b > 1) FROM (VALUES (2*3),(1)) v(b)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-constant-values-') as temp:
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
        print(len(expected), 'constant values observations matched PostgreSQL')


if __name__ == '__main__':
    main()
