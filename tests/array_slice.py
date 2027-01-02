"""Compare array_slice with PostgreSQL."""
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

        check("SELECT (ARRAY[1,2,3,4])[0:2]")
        check("SELECT ('[-2:1]={7,8,9,10}'::int[])[-1:99] AS clipped")
        check("SELECT (ARRAY[1,2,3])[5:7], (ARRAY[1])[3:1], (ARRAY[1])[NULL:3]")
        check("SELECT array_lower(('[-2:1]={7,8,9,10}'::int[])[-1:99],1)")
        check("CREATE TABLE numbers(n int)")
        check("INSERT INTO numbers VALUES (1),(8),(NULL),(4)")
        check("SELECT (array_agg(n ORDER BY n DESC NULLS FIRST))[0:3] FROM numbers")
        check("SELECT (array_agg(n::text ORDER BY n DESC NULLS LAST))[2:8] FROM numbers")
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
        print(len(expected), 'array_slice observations matched PostgreSQL')


if __name__ == '__main__':
    main()
