"""Compare oid_join with PostgreSQL."""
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

        source = Path(".cache/core-reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql")
        check("".join(source.read_text().splitlines(True)[1350:1360]))
        check("CREATE TABLE keys (id int, k smallint)")
        check("INSERT INTO keys SELECT i, 1 FROM generate_series(1,105) i")
        check("INSERT INTO keys VALUES (2,NULL),(2,3),(NULL,1)")
        for guard in ("b.k=1", "1=b.k", "b.k=2147483648"):
            check("SELECT a.id,b.k FROM keys a LEFT JOIN keys b ON a.id=b.id AND " + guard +
                  " ORDER BY a.id,b.k")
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
        print(len(expected), 'oid_join observations matched PostgreSQL')


if __name__ == '__main__':
    main()
