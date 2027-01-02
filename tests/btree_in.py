"""Check covered membership scans and duplicate elimination."""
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
            check("CREATE TABLE samples (k int,n int)")
            check("INSERT INTO samples VALUES (3,2),(1,4),(1,2),(2,3),(3,3),(3,3),(1,1),(9,2),(NULL,1)")
            check("CREATE INDEX sample_idx ON samples(k,n)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        for sql in ["SELECT k,n FROM samples WHERE k IN (1,3) AND n>1",
                    "SELECT k,n FROM samples WHERE k IN (3,1) AND n=3 ORDER BY k DESC,n DESC",
                    "SELECT k,n FROM samples WHERE k>=1 AND (k,n)<(3,2) ORDER BY k,n",
                    "SELECT k,n FROM samples WHERE (k,n)<=(3,2) AND k>=1 ORDER BY k DESC,n DESC",
                    "SELECT DISTINCT k FROM samples WHERE k IN (1,2,3)",
                    "SELECT DISTINCT k FROM samples WHERE k IN (1,2,3) ORDER BY k DESC",
                    "SELECT proname,proargtypes,pronamespace FROM pg_proc "
                    "WHERE proname='zzzzzz' AND (proname,proargtypes)>('abs',NULL) "
                    "AND pronamespace IN (1,2,3) AND proargtypes IN ('26 23','5077') "
                    "ORDER BY proname,proargtypes,pronamespace"]:
            check("EXPLAIN (COSTS OFF) "+sql)
            check(sql)
        check("SELECT DISTINCT k FROM samples WHERE k IN (3,1,3) ORDER BY k DESC LIMIT 1")
        check("SELECT k FROM samples WHERE k NOT IN (3,NULL) ORDER BY k")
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
            print(layout, len(actual), 'B-tree IN observations matched PostgreSQL')
