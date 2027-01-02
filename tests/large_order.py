"""Compare large_order with PostgreSQL."""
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

        check("CREATE TEMP TABLE samples (id int, n int)")
        check("INSERT INTO samples SELECT i,12000-i FROM generate_series(1,12000) i")
        check("INSERT INTO samples VALUES (12001,NULL)")
        check("SELECT id,n FROM samples ORDER BY n NULLS FIRST LIMIT 4")
        check("SELECT id,n FROM samples ORDER BY n OFFSET 11998")
        check("SELECT id,n FROM samples ORDER BY ctid DESC LIMIT 3")
        check("SELECT id,n FROM samples WHERE id>11990 AND id % 2 = 0 ORDER BY id")
        check("CREATE INDEX samples_n ON samples(n)")
        check("SELECT id,n FROM samples ORDER BY n LIMIT 3")
        check("BEGIN")
        check("DECLARE reverse_rows SCROLL CURSOR FOR SELECT id,n FROM samples ORDER BY n DESC")
        check("FETCH NEXT FROM reverse_rows")
        check("FETCH LAST FROM reverse_rows")
        check("FETCH BACKWARD FROM reverse_rows")
        check("ROLLBACK")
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
        print(len(expected), 'large_order observations matched PostgreSQL')


if __name__ == '__main__':
    main()
