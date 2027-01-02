"""Compare cursor_composite with PostgreSQL."""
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
            fields = [(c['name'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TYPE packet AS (code int)")
        check("CREATE TABLE original (k int, token packet)")
        check("INSERT INTO original VALUES (1,ROW(12)::packet),(2,NULL),(3,ROW(14)::packet)")
        check("BEGIN")
        check("DECLARE snapshot SCROLL CURSOR WITH HOLD FOR SELECT token FROM original ORDER BY k")
        check("COMMIT")
        check("DROP TABLE original")
        check("FETCH FIRST FROM snapshot")
        check("BEGIN")
        check("ALTER TYPE packet ADD ATTRIBUTE payload text")
        check("FETCH FIRST FROM snapshot")
        check("ROLLBACK")
        check("FETCH FIRST FROM snapshot")
        check("ALTER TYPE packet ADD ATTRIBUTE auxiliary int")
        check("ALTER TYPE packet ADD ATTRIBUTE active boolean")
        check("FETCH FIRST FROM snapshot")
        check("FETCH ALL FROM snapshot")
        check("CLOSE snapshot")
        check("DROP TYPE packet")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-cursor-composite-') as temp:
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
        print(len(expected), 'cursor_composite observations matched PostgreSQL')


if __name__ == '__main__':
    main()
