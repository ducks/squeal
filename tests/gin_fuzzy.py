"""Check sampled and exact GIN bitmap paths against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            return rows(events)

        def count(value):
            return int(check("SELECT count(*) FROM f WHERE a @> '" + value + "'")[0][0])

        check("SET enable_seqscan=off")
        check("CREATE TABLE f(a int[]) WITH (autovacuum_enabled=off)")
        check("CREATE INDEX f_gin ON f USING gin(a)")
        check("INSERT INTO f SELECT ARRAY[3,g] FROM generate_series(1,9000) g")
        assert check("SHOW gin_fuzzy_search_limit") == [["0"]]
        check("SET gin_fuzzy_search_limit=-1", "22023")
        check("SET gin_fuzzy_search_limit=500")
        assert count("{3}") == 9000
        check("SELECT gin_clean_pending_list('f_gin')")
        assert count("{3,12}") == 1
        sample = count("{3}")
        assert 1 < sample < 4500, sample
        grouped = "SELECT count(a) FROM f WHERE a @> '{3}'"
        estimate = int(check(grouped)[0][0])
        assert 1 < estimate < 4500, estimate
        check("SET enable_bitmapscan=off")
        check("SET enable_seqscan=on")
        assert check(grouped) == [["9000"]]
        check("SET enable_bitmapscan=on")
        check("SET enable_seqscan=off")
        check("BEGIN")
        check("SET LOCAL gin_fuzzy_search_limit=0")
        assert count("{3}") == 9000
        check("ROLLBACK")
        assert check("SHOW gin_fuzzy_search_limit") == [["500"]]
        check("RESET gin_fuzzy_search_limit")
        assert count("{3}") == 9000
        check("CREATE TABLE tags(a int[], b int[])")
        check("CREATE INDEX tag_index ON tags USING gin(a,b)")
        check("INSERT INTO tags VALUES ('{1}','{2}'),('{1,2}','{}'),('{3}',NULL)")
        strings = "SELECT string_agg((a,b)::text, ' ') FROM tags WHERE a @> '{1}' AND b @> '{}'"
        bitmap = check(strings)
        check("SET enable_bitmapscan=off")
        check("SET enable_seqscan=on")
        assert bitmap == check(strings) and bitmap[0][0] is not None
        print("Exact count 9000, sampled", sample)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for factory in [lambda: reference(root), lambda: Server(root / "db", root)]:
            server = factory()
            try:
                observe(server.port)
            finally:
                server.kill()
