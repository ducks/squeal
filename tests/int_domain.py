"""Positive and bounded integer domain checks across casts, writes and restart."""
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C'],
                            [e['fields']['M'] for e in events if e['tag'] == 'E' and code in ("23502", "23514")]))

        read = "SELECT id, n::int, opt::int FROM samples ORDER BY id"
        if not restart:
            check("CREATE DOMAIN positive AS int NOT NULL CHECK (value > 0)")
            check("CREATE DOMAIN bounded AS int CHECK (value >= -2 AND value < 5)")
            check("SELECT 0::positive", '23514')
            check("SELECT '{1,0}'::positive[]", "23514")
            check("SELECT '{NULL}'::positive[]", "23502")
            check("SELECT NULL::positive", '23502')
            check("SELECT 1::positive, NULL::bounded, (-2)::bounded")
            check("SELECT 5::bounded", '23514')
            check("CREATE TABLE samples (id int, n positive, opt bounded)")
            check("INSERT INTO samples (id) VALUES (1)", '23502')
            check("INSERT INTO samples VALUES (1, 4, NULL), (2, 3, 0)")
            check("INSERT INTO samples VALUES (3, 1, 2), (4, 0, 0)", '23514')
            check("UPDATE samples SET n = 0 WHERE id = 1", '23514')
            check("UPDATE samples SET n = NULL", '23502')
            check("UPDATE samples SET opt = 5", '23514')
            check(read)
            check("BEGIN")
            check("UPDATE samples SET n = 8 WHERE id = 1")
            check(read)
            check("ROLLBACK")
        check(read)
        check("INSERT INTO samples VALUES (5, NULL, 2)", '23502')
        check("INSERT INTO samples VALUES (6, 2, -3)", '23514')
        if restart:
            check("DROP TABLE samples")
            check("DROP DOMAIN positive")
            check("DROP DOMAIN bounded")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'integer domain observations matched PostgreSQL')
