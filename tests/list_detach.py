"""Compare list_detach with PostgreSQL."""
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

        check("CREATE TABLE tree(n int) PARTITION BY LIST(n)")
        check("CREATE TABLE absent PARTITION OF tree FOR VALUES IN (NULL)")
        check("CREATE TABLE zeroes PARTITION OF tree FOR VALUES IN (-1,0)")
        check("CREATE TABLE other PARTITION OF tree DEFAULT")
        check("INSERT INTO tree VALUES (-1),(0),(NULL),(9)")
        check("SELECT * FROM absent")
        check("SELECT * FROM zeroes ORDER BY n")
        check("PREPARE pin(int) AS INSERT INTO other VALUES ($1)")
        check("EXECUTE pin(NULL)", "23514")
        check("EXECUTE pin(0)", "23514")
        check("BEGIN")
        check("ALTER TABLE tree DETACH PARTITION absent")
        check("EXECUTE pin(NULL)")
        check("ROLLBACK")
        check("EXECUTE pin(NULL)", "23514")
        check("ALTER TABLE tree DETACH PARTITION absent")
        check("SELECT * FROM absent")
        check("SELECT * FROM tree ORDER BY n")
        check("EXECUTE pin(NULL)")
        check("CREATE TABLE more PARTITION OF tree FOR VALUES IN (NULL)", "23514")
        check("DROP TABLE zeroes")
        check("EXECUTE pin(0)")
        check("SELECT * FROM other ORDER BY n")
        check("DROP TABLE tree, absent")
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
        print(len(expected), 'list_detach observations matched PostgreSQL')


if __name__ == '__main__':
    main()
