"""Check invalid unique index state."""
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
            warnings = [tuple(e["fields"].get(k) for k in ("S", "C", "M", "H"))
                        for e in events if e["tag"] == "N"]
            results.append((sql, rows(events), details, warnings))

        state = ("SELECT indisunique,indisvalid,indisready,indislive FROM pg_index "
                 "WHERE indexrelid='failed_key'::regclass")
        if not restart:
            check("CREATE TABLE samples(k text, id int)")
            check("INSERT INTO samples VALUES ('a',1),('a',2)")
            check("CREATE UNIQUE INDEX failed_key ON samples(k)", "23505")
            check("CREATE UNIQUE INDEX CONCURRENTLY failed_key ON samples(k)", "23505")
            check(state)
            check("INSERT INTO samples VALUES ('a',3)")
            check("VACUUM FULL samples")
            check(state)
            check("REINDEX TABLE samples", "23505")
            check("REINDEX INDEX CONCURRENTLY failed_key", "23505")
            check(state.replace("failed_key", "failed_key_ccnew"))
            check("REINDEX INDEX CONCURRENTLY failed_key", "23505")
            check(state.replace("failed_key", "failed_key_ccnew1"))
            check(state)
        else:
            check(state)
            for suffix in ["_ccnew", "_ccnew1"]:
                check(state.replace("failed_key", "failed_key" + suffix))
                check("DROP INDEX failed_key" + suffix)
            check("DELETE FROM samples WHERE id>1")
            check("VACUUM FULL samples")
            check(state)
            for level in ["notice", "warning", "error"]:
                check(f"SET client_min_messages = {level}")
                check("REINDEX TABLE CONCURRENTLY samples")
                check(state)
            check("RESET client_min_messages")
            check("REINDEX TABLE samples")
            check(state)
            check("INSERT INTO samples VALUES ('a',4)", "23505")
            check("DROP INDEX failed_key")
            check("INSERT INTO samples VALUES ('a',5)")
            check("CREATE UNIQUE INDEX CONCURRENTLY failed_key ON samples(k)", "23505")
            check("DROP INDEX failed_key")
        check("SELECT * FROM samples ORDER BY id")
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
            print(layout, len(actual), 'invalid unique observations matched PostgreSQL')
