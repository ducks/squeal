"""Compare array_prefix with PostgreSQL."""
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

        check("CREATE TEMP TABLE series (id int, n int)")
        check("INSERT INTO series SELECT i,12000-i FROM generate_series(1,12000) i")
        relation = "(SELECT * FROM series UNION ALL SELECT NULL,NULL) d"
        check("SELECT (array_agg(id ORDER BY n NULLS FIRST))[0:6], "
              "(array_agg(n::text ORDER BY n::text DESC NULLS LAST))[3:9] FROM " + relation)
        check("SELECT (array_agg(n ORDER BY n DESC NULLS LAST))[2:7], "
              "(array_agg(n ORDER BY n DESC NULLS LAST))[6:10] FROM " + relation)
        check("SELECT (array_agg(id ORDER BY id))[1:3],array_agg(id ORDER BY id) FROM " + relation + " WHERE id<15")
        check("SELECT (array_agg(n ORDER BY n))[2:5] FROM " + relation + " WHERE id=13000")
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
        print(len(expected), 'array_prefix observations matched PostgreSQL')


if __name__ == '__main__':
    main()
