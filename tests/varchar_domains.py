"""Compare varchar domain typing, dependencies and storage with PostgreSQL."""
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

        if not restart:
            check("CREATE DOMAIN code AS varchar")
            check("CREATE TABLE dictionary (item code)")
            check("INSERT INTO dictionary VALUES ('one'),('two'),(NULL),('two')")
            check("DROP DOMAIN code", "2BP01")
        check("SELECT typtype, typbasetype, typcollation FROM pg_type WHERE typname='code'")
        check("SELECT item FROM dictionary WHERE item='two'")
        check("SELECT item::text FROM dictionary WHERE item < 'two'::varchar")
        check("SELECT 'abc'::code = 'abc'::text AS eq, 'cat'::code <> 'dog'::code AS ne")
        if restart:
            check("DROP TABLE dictionary")
            check("DROP DOMAIN code")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-varchar-domain-') as temp:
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
        print(len(expected), 'varchar domain observations matched PostgreSQL')


if __name__ == '__main__':
    main()
