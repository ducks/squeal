"""Compare typed Bloom indexes, filters, and maintenance with PostgreSQL."""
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
            check("CREATE TABLE notes (i int, label text, fee numeric)")
            check("INSERT INTO notes SELECT x, x::text, x/10 FROM generate_series(1,1000) t(x)")
            check("INSERT INTO notes VALUES (NULL,NULL,NULL),(1,'test',4.500)")
            for arg in ("n_distinct_per_range=-1.2", "false_positive_rate=0.00008", "false_positive_rate=0.27"):
                check(f"CREATE INDEX bad ON notes USING brin(i int4_bloom_ops({arg}))", "22023")
            check("CREATE INDEX bad ON notes USING brin(i text_bloom_ops)", "42804")
            check("CREATE INDEX bad ON notes USING brin(i unknown_bloom_ops)", "42704")
            check("CREATE INDEX notes_idx ON notes USING brin("
                  "i int4_bloom_ops(false_positive_rate=0.01,n_distinct_per_range=-0.5), "
                  "label text_bloom_ops, fee numeric_bloom_ops) WITH (pages_per_range=1)")
            check("CREATE TABLE mixed (d date, b bytea, s smallint, l bigint, c character, "
                  "n name, t time, z timetz, ts timestamp, tz timestamptz, dtn interval, "
                  "r real, f double precision, u uuid, o oid, a macaddr, net inet, "
                  "prefix cidr, p pg_lsn, ch \"char\")")
            check("INSERT INTO mixed VALUES ('2022-10-05','x',-4,3,'a','n','12:00','02:30+03',"
                  "'2002-01-01','2002-01-01+00','1 day','-0','NaN',"
                  "'11223344-1122-3344-5566-778899aabbcc', 30, '00:11:22:33:44:55',"
                  "'127.0.0.1','127/8','0/1','a')")
            check("CREATE INDEX mixed_idx ON mixed USING brin ("
                  "d date_bloom_ops, b bytea_bloom_ops, s int2_bloom_ops, l int8_bloom_ops, "
                  "c bpchar_bloom_ops,n name_bloom_ops, t time_bloom_ops,z timetz_bloom_ops, "
                  "ts timestamp_bloom_ops,tz timestamptz_bloom_ops,dtn interval_bloom_ops, "
                  "r float4_bloom_ops, f float8_bloom_ops,u uuid_bloom_ops,o oid_bloom_ops, "
                  "a macaddr_bloom_ops,net inet_bloom_ops,prefix inet_bloom_ops,"
                  "p pg_lsn_bloom_ops,ch char_bloom_ops) WITH (pages_per_range=1)")
            check("INSERT INTO mixed (p) VALUES (NULL)")
        check("SELECT pg_get_indexdef('notes_idx'::regclass)")
        check("SELECT relnatts, reloptions FROM pg_class WHERE relname='notes_idx'")
        check("SELECT indkey, indclass, indnkeyatts FROM pg_index WHERE indexrelid='notes_idx'::regclass")
        check("SET enable_seqscan = off")
        for predicate in ("c='a'::bpchar", "prefix='127.0.0.0/8'::inet", "prefix='127/8'::cidr",
                          "prefix='127.0.0.4/8'::inet"):
            statement = f"SELECT array_agg(ctid) FROM mixed WHERE {predicate}"
            check("EXPLAIN (COSTS OFF) " + statement)
            check(statement)
        check("EXPLAIN (COSTS OFF) SELECT * FROM notes WHERE i=42")
        check("EXPLAIN (COSTS OFF) SELECT * FROM notes WHERE label='test'")
        for predicate in ("i=111", "i=1", "label='test'", "label='missing'", "fee=4.5",
                          "fee IS NULL", "i IS NOT NULL", "label IS NULL"):
            check(f"SELECT count(*) FROM notes WHERE {predicate}")
        for predicate in ("r=0", "f='NaN'", "p='0/1'", "p IS NULL", "p IS NOT NULL",
                          "c='a'", "dtn='24 hours'", "prefix='127.0.0.0/8'", "s=-4"):
            check(f"SELECT count(*) FROM mixed WHERE {predicate}")
        if restart:
            check("SELECT brin_desummarize_range('notes_idx',0)")
            check("INSERT INTO notes VALUES (1001,'new',4.50)")
            check("SELECT brin_summarize_new_values('notes_idx')")
            check("UPDATE notes SET i=1200 WHERE i=1")
            check("SELECT count(*) FROM notes WHERE i=1200")
            check("DELETE FROM notes WHERE i=111")
            check("SELECT count(*) FROM notes WHERE i=111")
            check("SELECT count(*) FROM notes WHERE fee=4.5")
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
            print(layout, len(actual), 'BRIN Bloom observations matched PostgreSQL')
