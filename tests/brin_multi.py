"""Check BRIN interval compaction and multi-column scans."""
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
            check("CREATE TABLE samples(a int,d date,b bigint)")
            check("INSERT INTO samples SELECT i, date '1999-12-31'+i, i FROM generate_series(1,100) t(i)")
            check("INSERT INTO samples VALUES (NULL,NULL,NULL),(7777,'2030-01-01',-75)")
            for option in ["values_per_range=7","values_per_range=257","bad_option=42"]:
                check(f"CREATE INDEX bad ON samples USING brin(a int4_minmax_multi_ops({option}))","22023")
            check("CREATE INDEX samples_idx ON samples USING brin(a int4_minmax_multi_ops(values_per_range=9),"
                  "d date_minmax_multi_ops,b int8_minmax_multi_ops)")
        check("SELECT pg_get_indexdef('samples_idx'::regclass)")
        check("SELECT indkey,indclass FROM pg_index WHERE indexrelid='samples_idx'::regclass")
        check("SET enable_seqscan=off")
        for condition in ["a = 68", "a >= 65", "a < -1", "a = 7000", "a IS NULL",
                          "d = '2020-11-09'::date", "b <= '-2'::bigint"]:
            select = f"SELECT count(ctid) FROM samples WHERE {condition}"
            # PostgreSQL decorates negative integers and bigint constants
            # with explicit casts. Compare scan choice for these probes.
            if condition in {"a < -1", "b <= '-2'::bigint"}:
                plan = rows(query(client,"EXPLAIN (COSTS OFF) " + select))
                assert any("Bitmap Index Scan on samples_idx" in row[0] for row in plan),plan
            else:
                check("EXPLAIN (COSTS OFF) " + select)
            check(select)
        if not restart:
            check("UPDATE samples SET a=7000 WHERE a=42")
            check("INSERT INTO samples VALUES (-23,'2001-01-01',7778)")
            check("SELECT brin_desummarize_range('samples_idx',0)")
        else:
            check("SELECT brin_summarize_range('samples_idx',0)")
            check("SELECT count(ctid) FROM samples WHERE a=7000")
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
            print(layout, len(actual), 'BRIN minmax-multi observations matched PostgreSQL')
