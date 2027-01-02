"""Compare union_stream with PostgreSQL."""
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
        relation = "(SELECT * FROM samples UNION ALL SELECT NULL, NULL) d"
        check("SELECT min(id), max(id), count(*),count(n) FROM " + relation)
        check("SELECT sum(n), count(*) FROM " + relation + " WHERE n<10")
        check("SELECT * FROM " + relation + " OFFSET 11999 LIMIT 3")
        check("SELECT count(*),sum(id) FROM (SELECT 1 AS id,2 AS n UNION ALL SELECT * FROM samples) d")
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
        print(len(expected), 'union_stream observations matched PostgreSQL')


if __name__ == '__main__':
    main()
