"""Compare prepared_path with PostgreSQL."""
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

        for schema, value in [("west",1),("east",2)]:
            check("CREATE SCHEMA "+schema)
            check(f"CREATE TABLE {schema}.src(n int)")
            check(f"INSERT INTO {schema}.src VALUES ({value})")
        check("CREATE SCHEMA third")
        check("CREATE TABLE third.src(n text)")
        check("SET search_path TO east,west")
        check("PREPARE current_data AS SELECT n FROM src")
        check("PREPARE fixed AS SELECT n FROM west.src")
        check("EXECUTE current_data")
        check("EXECUTE fixed")
        check("SET search_path TO west")
        check("EXECUTE current_data")
        check("EXECUTE fixed")
        check("SET search_path TO third")
        check("EXECUTE current_data", "0A000")
        check("SET search_path TO east")
        check("EXECUTE current_data")
        check("EXECUTE fixed")
        check("CREATE TEMP TABLE src(n int)")
        check("INSERT INTO pg_temp.src VALUES (3)")
        check("SET search_path TO west")
        check("EXECUTE current_data")
        check("EXECUTE fixed")
        check("DROP TABLE pg_temp.src")
        check("EXECUTE current_data")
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
        print(len(expected), 'prepared_path observations matched PostgreSQL')


if __name__ == '__main__':
    main()
