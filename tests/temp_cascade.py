"""Compare temp_cascade with PostgreSQL."""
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
            notices=[e['fields']['M'] for e in events if e['tag']=='N']
            results.append((sql,fields,rows(events),code,notices))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("DROP TABLE IF EXISTS meters CASCADE")
        check("CREATE TEMP TABLE meters(n int)")
        check("INSERT INTO meters VALUES (13)")
        check("CREATE TEMP VIEW current_meters AS SELECT * FROM meters")
        check("DROP TABLE meters", "2BP01")
        check("BEGIN")
        check("DROP TABLE meters CASCADE")
        check("ROLLBACK")
        check("SELECT * FROM current_meters")
        check("CREATE TEMP VIEW reading AS SELECT n FROM current_meters")
        check("DROP TABLE IF EXISTS meters CASCADE")
        check("CREATE TEMP TABLE meters(n int)")
        check("CREATE TEMP VIEW current_meters AS SELECT * FROM meters")
        check("SET client_min_messages TO warning")
        check("DROP TABLE meters CASCADE")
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
        print(len(expected), 'temp_cascade observations matched PostgreSQL')


if __name__ == '__main__':
    main()
