"""Compare uuid_series with PostgreSQL."""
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

        check("CREATE TEMP TABLE samples(id serial NOT NULL, u uuid, n int, extra_value int default 42)")
        check("INSERT INTO samples (n,u) SELECT i, ('00000000-0000-0000-0000-' || "
              "to_char(i, '000000000000FM'))::uuid FROM generate_series(1,12000) g(i)")
        check("SELECT count(*) FROM samples")
        check("SELECT count(*) FROM samples WHERE id = n AND extra_value = 42")
        check("SELECT count(*) FROM samples WHERE id=12000 AND u = '00000000-0000-0000-0000-000000012000'::uuid")
        check("INSERT INTO samples DEFAULT VALUES")
        check("SELECT count(*) FROM samples WHERE id=12001 AND u IS NULL AND n IS NULL AND extra_value=42")
        check("INSERT INTO samples (n,u) SELECT i, NULL::uuid FROM generate_series(1,0) g(i)")
        check("SELECT count(*) FROM samples")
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
        print(len(expected), 'uuid_series observations matched PostgreSQL')


if __name__ == '__main__':
    main()
