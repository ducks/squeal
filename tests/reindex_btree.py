"""Check a concurrent B-tree rebuild and its catalog identity."""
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

        def identity():
            result = rows(query(client, "SELECT 'a_idx'::regclass::oid, 'b_idx'::regclass::oid"))
            assert len(result) == 1
            return result[0]

        if not restart:
            check("CREATE TABLE metrics (a int, b int) WITH (fillfactor=10)")
            check("INSERT INTO metrics SELECT x,x+10 FROM generate_series(1,90) s(x)")
            check("CREATE INDEX a_idx ON metrics USING btree (a)")
            check("CREATE INDEX b_idx ON metrics USING btree (b DESC)")
            check("COMMENT ON INDEX a_idx IS 'a comment'")
            check("CREATE UNIQUE INDEX ab_unique ON metrics (a,b)")
            check("COMMENT ON INDEX ab_unique IS 'unique comment'")
            check("UPDATE metrics SET a=-a WHERE a<10")
            check("BEGIN")
            check("REINDEX INDEX CONCURRENTLY a_idx","25001")
            check("ROLLBACK")
            check("REINDEX INDEX CONCURRENTLY absent_idx","42P01")
            check("REINDEX INDEX CONCURRENTLY metrics","42809")
        def unique_oid():
            result = rows(query(client, "SELECT 'ab_unique'::regclass::oid"))
            assert len(result) == 1
            return result[0]

        other = identity()
        old_unique = unique_oid()
        check("REINDEX INDEX CONCURRENTLY ab_unique")
        assert unique_oid() != old_unique and identity() == other
        check("SELECT pg_get_indexdef('ab_unique'::regclass)")
        check("SELECT obj_description('ab_unique'::regclass,'pg_class')")
        check("INSERT INTO metrics VALUES (20,30)", "23505")
        before = identity()
        if not restart:
            check("REINDEX INDEX CONCURRENTLY a_idx")
        else:
            check("REINDEX INDEX CONCURRENTLY public.b_idx")
        after = identity()
        assert (before[0] != after[0], before[1] != after[1]) == (not restart, restart)
        check("SELECT pg_get_indexdef('a_idx'::regclass)")
        check("SELECT pg_get_indexdef('b_idx'::regclass)")
        check("SELECT obj_description('a_idx'::regclass,'pg_class')")
        check("SET enable_seqscan=off")
        check("SELECT a,b FROM metrics ORDER BY a LIMIT 8")
        check("SELECT a,b FROM metrics ORDER BY b DESC LIMIT 8")
        check("SELECT count(*) FROM metrics WHERE a>20")
        check("SELECT count(*) FROM metrics WHERE b=30")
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
            print(layout, len(actual), 'B-tree reindex observations matched PostgreSQL')
