"""Check analyzed plans and lossy block counts."""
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
            check("CREATE TABLE samples(a int)")
            check("INSERT INTO samples VALUES (1),(2),(3),(7),(NULL)")
            check("CREATE INDEX nums ON samples USING brin(a)")
            check("CREATE TABLE durations(i interval)")
            check("INSERT INTO durations VALUES ('1 year'), ('5 years')")
            check("CREATE INDEX period_index ON durations USING brin(i)")
        check("SET enable_seqscan=off")
        for condition in ["a = 1", "a = 4", "a = 9", "a < 8"]:
            check("EXPLAIN (ANALYZE,TIMING OFF,COSTS OFF,SUMMARY OFF,BUFFERS OFF) "
                  f"SELECT * FROM samples WHERE {condition}")
        check("SET intervalstyle=postgres_verbose")
        check("EXPLAIN (ANALYZE,TIMING OFF,COSTS OFF,SUMMARY OFF,BUFFERS OFF) "
              "SELECT * FROM durations WHERE i='-2 years'::interval")
        if not restart:
            check("INSERT INTO samples VALUES (9)")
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
                    with closing(NamedClient(server.port)) as client:
                        unsupported = ("EXPLAIN (ANALYZE,TIMING OFF,COSTS OFF,SUMMARY OFF,BUFFERS OFF) "
                                       "SELECT a+1 FROM samples")
                        assert error_code(query(client, unsupported)) == "0A000"
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'BRIN analyze observations matched PostgreSQL')
