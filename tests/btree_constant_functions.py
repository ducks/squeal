"""Check immutable SQL function expression keys."""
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
            results.append((sql, rows(events), code))

        if not restart:
            check("CREATE TABLE readings (a text)")
            check("CREATE FUNCTION score() RETURNS int IMMUTABLE LANGUAGE sql RETURN 42")
            check("CREATE INDEX score_idx ON readings (score())")
            check("INSERT INTO readings VALUES ('a'), ('b'), (NULL)")
            check("CREATE INDEX alternate ON readings (score())")
            check("UPDATE readings SET a='d' WHERE a='a'")
            check("CREATE FUNCTION changing() RETURNS int LANGUAGE sql RETURN 43")
        check("SELECT pg_get_indexdef('score_idx'::regclass)")
        check("SELECT indkey,indclass FROM pg_index WHERE indexrelid='score_idx'::regclass")
        check("SELECT count(*) FROM readings WHERE score()=42")
        check("DROP FUNCTION score()", "2BP01")
        if restart:
            check("DROP TABLE readings")
            check("DROP FUNCTION score()")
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
                    if not restart:
                        with closing(NamedClient(server.port)) as client:
                            invalid = "CREATE INDEX bad ON readings(changing())"
                            assert error_code(query(client, invalid)) == "42P17"
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'constant B-tree observations matched PostgreSQL')
