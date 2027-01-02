"""Check BRIN indexes on immutable function expressions."""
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
            check("CREATE TABLE samples (a text)")
            check("CREATE FUNCTION fixed_key() RETURNS int LANGUAGE sql IMMUTABLE RETURN 43")
            check("CREATE INDEX fixed_idx ON samples USING brin(fixed_key())")
            check("INSERT INTO samples VALUES ('a'), (NULL)")
            check("CREATE INDEX second_idx ON samples USING brin(fixed_key()) WITH (pages_per_range=2)")
            check("UPDATE samples SET a='b' WHERE a='a'")
            check("REINDEX INDEX CONCURRENTLY fixed_idx")
        for name in ['fixed_idx', 'second_idx']:
            check(f"SELECT pg_get_indexdef('{name}'::regclass)")
            check(f"SELECT indkey,indclass FROM pg_index WHERE indexrelid='{name}'::regclass")
            check(f"SELECT brin_desummarize_range('{name}',0)")
            check(f"SELECT brin_summarize_range('{name}',0)")
        check("SELECT count(*) FROM samples WHERE fixed_key()=43")
        check("DROP FUNCTION fixed_key()", "2BP01")
        if restart:
            check("DROP TABLE samples")
            check("DROP FUNCTION fixed_key()")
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
            print(layout, len(actual), 'BRIN expression observations matched PostgreSQL')
