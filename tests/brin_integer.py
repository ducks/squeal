"""Compare integer BRIN scans, page grouping options and persistent updates."""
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
            results.append((sql, rows(events)))

        if not restart:
            check("CREATE TABLE logs (seq integer, level integer) WITH (fillfactor=80)")
            check("INSERT INTO logs SELECT i/100,i%100 FROM generate_series(1,10000) t(i)")
            for n in (0, -1, 131073):
                check(f"CREATE INDEX invalid ON logs USING brin(seq) WITH (pages_per_range={n})", '22023')
            check("CREATE INDEX seq_brin ON logs USING brin(seq) WITH (pages_per_range=2)")
            check("CREATE INDEX level_brin ON logs USING brin(level) WITH (pages_per_range=2)")
            check("VACUUM ANALYZE logs")
            check("EXPLAIN (COSTS OFF) SELECT * FROM logs WHERE seq = 1")
            check("EXPLAIN (COSTS OFF) SELECT * FROM logs WHERE level = 1")
            check("INSERT INTO logs VALUES (NULL,NULL),(-2,1),(500,500)")
            check("BEGIN")
            check("DELETE FROM logs WHERE seq = 30")
            check("SELECT count(*) FROM logs WHERE seq = 30")
            check("ROLLBACK")
            check("UPDATE logs SET seq = 501 WHERE seq = 500")
            check("DELETE FROM logs WHERE seq = 50")
        check("SELECT pg_get_indexdef('seq_brin'::regclass)")
        check("SET enable_seqscan = off")
        for op in ['= 30', '= 50', '< 1', '<= 1', '> 500', '>= 501', '= -2']:
            check(f"SELECT count(*) FROM logs WHERE seq {op}")
        check("RESET enable_seqscan")
        if restart:
            check("TRUNCATE logs")
            check("INSERT INTO logs VALUES (42,3)")
            check("SELECT * FROM logs WHERE seq = 42")
            check("CREATE TABLE extrema (a int2, b int8)")
            check("CREATE INDEX ON extrema USING brin(a)")
            check("CREATE INDEX ON extrema USING brin(b)")
            check("INSERT INTO extrema VALUES (-32768, -9223372036854775808), "
                  "(32767,9223372036854775807), (0,0), (NULL,NULL)")
            check("SET enable_seqscan = off")
            check("SELECT * FROM extrema WHERE b > 2")
            check("SELECT * FROM extrema WHERE a = -32768")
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
            print(layout, len(actual), 'integer BRIN observations matched PostgreSQL')
