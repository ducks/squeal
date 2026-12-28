"""Compare session-held cursor lifetime with PostgreSQL."""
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
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE logs (id int)")
        check("INSERT INTO logs VALUES (3),(1),(2)")
        check("DECLARE history SCROLL CURSOR WITH HOLD FOR SELECT id FROM logs ORDER BY id")
        check("SELECT name,is_holdable FROM pg_cursors ORDER BY name")
        check("FETCH NEXT FROM history")
        check("BEGIN")
        check("FETCH NEXT FROM history")
        check("DECLARE aborted CURSOR WITH HOLD FOR SELECT 3")
        check("ROLLBACK")
        check("FETCH NEXT FROM aborted", "34000")
        check("FETCH NEXT FROM history")
        check("BEGIN")
        check("DECLARE snapshot CURSOR WITH HOLD FOR SELECT id FROM logs ORDER BY id")
        check("DECLARE short_lived CURSOR WITHOUT HOLD FOR SELECT 7")
        check("COMMIT")
        check("FETCH NEXT FROM short_lived", "34000")
        check("DROP TABLE logs")
        check("FETCH ALL FROM snapshot")
        check("MOVE BACKWARD ALL IN history")
        check("FETCH ALL FROM history")
        check("BEGIN")
        check("DECLARE history CURSOR WITH HOLD FOR SELECT 1", "42P03")
        check("ROLLBACK")
        check("SELECT name,is_holdable FROM pg_cursors ORDER BY name")
        check("CLOSE snapshot")
        check("CLOSE ALL")
        check("SELECT name,is_holdable FROM pg_cursors ORDER BY name")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-held-cursors-') as temp:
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
        print(len(expected), 'held cursor observations matched PostgreSQL')


if __name__ == '__main__':
    main()
