"""Check typed minmax bounds and multicolumn scans."""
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
            check("CREATE TABLE readings(i int, t text, d date, n numeric, c character(4)) "
                  "WITH (fillfactor=10,autovacuum_enabled=false)")
            check("INSERT INTO readings SELECT x, x::text,date '2000-01-01'+x,x::numeric,'hey' "
                  "FROM generate_series(1,105) t(x)")
            check("INSERT INTO readings VALUES (NULL,NULL,NULL,NULL,NULL)")
            check("CREATE INDEX range_idx ON readings USING brin (t, i int4_minmax_ops, d, n, c) "
                  "WITH (pages_per_range=1)")
            check("CREATE TABLE wide(a text, b text)")
            check("INSERT INTO wide VALUES (repeat('z',2000),repeat('x',2000))")
            check("CREATE INDEX wide_idx ON wide USING brin (a, b)")
            check("DELETE FROM wide")
            check("VACUUM wide")
            check("INSERT INTO wide VALUES (repeat('a',1800),repeat('b',1800))")
            check("INSERT INTO wide VALUES ('q','w')")
        check("SELECT pg_get_indexdef('range_idx'::regclass)")
        check("SELECT indkey,indclass FROM pg_index WHERE indexrelid='range_idx'::regclass")
        check("SET enable_seqscan=off")
        check("EXPLAIN (COSTS OFF) SELECT * FROM wide WHERE b < '0'")
        check("SELECT count(*) FROM wide WHERE b<'0'")
        check("SELECT count(*) FROM wide WHERE b<'q'")
        for condition in ["i>85", "t<'12'", "t IS NULL", "n>=97.0", "d=date '2000-03-21'",
                          "n IS NOT NULL", "c='hey'::bpchar", "c='hello'::bpchar"]:
            check("EXPLAIN (COSTS OFF) SELECT array_agg(ctid) FROM readings WHERE "+condition)
            check("SELECT i FROM readings WHERE "+condition+" ORDER BY i")
        if not restart:
            check("UPDATE readings SET t='aaaa' WHERE i>77")
            check("DELETE FROM readings WHERE i>=90")
            check("INSERT INTO readings VALUES(200,'x',NULL,210,'z')")
        else:
            check("SELECT brin_desummarize_range('range_idx',0)")
            check("SELECT i FROM readings WHERE t='aaaa' ORDER BY i")
            check("SELECT brin_summarize_range('range_idx',0)")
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
            print(layout, len(actual), 'BRIN minmax observations matched PostgreSQL')
