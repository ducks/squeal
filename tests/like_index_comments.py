"""Check LIKE index descriptions."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE source(id int PRIMARY KEY, code text)")
            check("CREATE INDEX manual ON source(code)")
            check("COMMENT ON INDEX source_pkey IS 'primary'")
            check("COMMENT ON INDEX manual IS 'lookup'")
            check("CREATE TABLE recreated(LIKE source INCLUDING ALL)")
            check("CREATE TABLE silent(LIKE source INCLUDING INDEXES)")
            check("DROP TABLE source")
        for name in ["recreated_pkey","recreated_code_idx","silent_pkey","silent_code_idx"]:
            check(f"SELECT description FROM pg_description WHERE classoid='pg_class'::regclass AND objoid='{name}'::regclass")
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
            print(layout, len(actual), 'LIKE index description observations matched PostgreSQL')
