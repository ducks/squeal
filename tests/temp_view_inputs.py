"""Compare temp_view_inputs with PostgreSQL."""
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

        check("CREATE TABLE readings(sensor int)")
        check("INSERT INTO readings VALUES (2),(6),(8)")
        check("CREATE INDEX readings_sensor ON readings(sensor)")
        check("CREATE UNIQUE INDEX unique_sensor ON readings(sensor)")
        check("CREATE TEMP VIEW latest AS SELECT 9 AS n")
        check("SELECT * FROM latest")
        check("CREATE OR REPLACE TEMP VIEW latest AS SELECT 4+(SELECT max(sensor) FROM readings) AS n")
        check("SELECT n FROM latest")
        check("BEGIN")
        check("INSERT INTO readings VALUES (23)")
        check("SELECT n FROM latest")
        check("ROLLBACK")
        check("SELECT n FROM latest")
        check("INSERT INTO readings VALUES (42)")
        check("SELECT n FROM latest")
        check("CREATE OR REPLACE TEMP VIEW latest AS SELECT 1+(SELECT min(sensor) FROM readings) AS n")
        check("SELECT n FROM latest")
        check("DROP TABLE readings","2BP01")
        check("DROP VIEW latest")
        check("SELECT sensor FROM readings ORDER BY sensor")
        check("CREATE TEMP TABLE readings_sensor(k int)")
        check("DROP TABLE readings_sensor")
        check("DROP TABLE readings")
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
        print(len(expected), 'temp_view_inputs observations matched PostgreSQL')


if __name__ == '__main__':
    main()
