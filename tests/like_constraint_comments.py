"""Check LIKE constraint descriptions."""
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
            check("CREATE TABLE elements(id int NOT NULL, k int CONSTRAINT positive CHECK(k>0))")
            check("COMMENT ON CONSTRAINT positive ON elements IS 'positive values'")
            check("COMMENT ON CONSTRAINT elements_id_not_null ON elements IS 'required'")
            check("CREATE TABLE all_copy(LIKE elements INCLUDING ALL)")
            check("CREATE TABLE notes_only(LIKE elements INCLUDING COMMENTS)")
            check("CREATE TABLE bare(LIKE elements INCLUDING CONSTRAINTS)")
            check("DROP TABLE elements")
        for table in ["all_copy","notes_only","bare"]:
            check(f"SELECT conname,description FROM pg_description,pg_constraint c WHERE classoid='pg_constraint'::regclass AND objoid=c.oid AND c.conrelid='{table}'::regclass ORDER BY conname")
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
            print(layout, len(actual), 'LIKE constraint description observations matched PostgreSQL')
