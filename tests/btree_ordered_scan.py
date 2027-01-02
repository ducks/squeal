"""Check covered multicolumn scans and row comparisons."""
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
            check("CREATE TABLE entries (k text,n int)")
            check("INSERT INTO entries VALUES ('a',2), ('b',3), ('a',1), ('b',1), (NULL,1)")
            check("CREATE INDEX entry_idx ON entries(k,n)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        for sql in ["SELECT n FROM entries WHERE n=1 ORDER BY k,n",
                    "SELECT k,n FROM entries WHERE n=1 ORDER BY k DESC,n DESC",
                    "SELECT k,n FROM entries WHERE (k,n)>('a',1) ORDER BY k,n LIMIT 1",
                    "SELECT k,n FROM entries WHERE (k,n)>('a',NULL) ORDER BY k,n",
                    "SELECT proname,proargtypes,pronamespace FROM pg_proc "
                    "WHERE (proname,pronamespace) > ('abs',0) ORDER BY proname,proargtypes,pronamespace LIMIT 1"]:
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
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
            print(layout, len(actual), 'ordered B-tree observations matched PostgreSQL')
