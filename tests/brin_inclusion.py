"""Check inclusion summaries and mixed BRIN operator classes."""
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
            check("CREATE TABLE regions (a inet,b int4range,c box,d int) WITH (fillfactor=10)")
            check("INSERT INTO regions VALUES ('127.0.0.1','[1,6)','(5,6),(0,0)',10),"
                  "('10.3.0.0/16','[8,12)','(7,3),(5,1)',11),"
                  "(NULL,NULL,NULL,NULL),('::1','empty',NULL,14)")
            check("CREATE INDEX region_idx ON regions USING brin (a,b,c,d) WITH (pages_per_range=1)")
            check("CREATE TABLE netvalues (n inet)")
            check("INSERT INTO netvalues SELECT inet '10.0.0.1' + i FROM generate_series(1,100) s(i)")
            check("CREATE INDEX net_idx ON netvalues USING brin(n)")
            check("CREATE TABLE prices (n numrange)")
            check("CREATE INDEX prices_idx ON prices USING brin(n)")
            check("INSERT INTO prices VALUES ('empty'),('[-1.2,0)'),('(0,1.4]')")
        check("SELECT pg_get_indexdef('region_idx'::regclass)")
        check("SELECT indkey,indclass FROM pg_index WHERE indexrelid='region_idx'::regclass")
        check("SET enable_seqscan=off")
        for condition in ["a << '127/8'::inet", "a >>= '10.3.80.17'::inet", "a IS NULL",
                          "b @> 3", "b = 'empty'::int4range", "b <@ '(,)'::int4range",
                          "c @> '(3,4)'::point", "c && '(8,9),(0,0)'::box", "d>9"]:
            select = f"SELECT array_agg(ctid) FROM regions WHERE {condition}"
            check("EXPLAIN (COSTS OFF) "+select)
            check(select)
        check("SELECT count(ctid) FROM netvalues WHERE n='10.0.0.99'")
        check("SELECT array_agg(ctid) FROM prices WHERE n @> 0.12::numeric")
        if not restart:
            check("UPDATE regions SET b='empty' WHERE d=10")
            check("SELECT brin_desummarize_range('region_idx',0)")
            check("INSERT INTO regions VALUES ('127.0.0.42','[2,8)','(5,4),(3,2)',15)")
        else:
            check("SELECT brin_summarize_range('region_idx',0)")
            check("SELECT array_agg(ctid) FROM regions WHERE b @> 3")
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
            print(layout, len(actual), 'BRIN inclusion observations matched PostgreSQL')
