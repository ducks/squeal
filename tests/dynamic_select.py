"""Check dynamic SELECT INTO, scalar FOR and TID collections."""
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
            details = [(e['fields']['S'], e['fields']['C'], e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] in ('N','E')]
            results.append((sql, rows(events), details))

        check("DO $$ DECLARE good boolean; BEGIN EXECUTE 'SELECT 2 <> 1' INTO good; "
              "RAISE INFO 'computed %',good; RAISE WARNING 'warning %',good; "
              "RAISE NOTICE 'done'; END $$")
        if not restart:
            check("CREATE TABLE history (a int)")
            check("INSERT INTO history VALUES (2),(1),(4)")
            check("SELECT array_agg(ctid) FROM history WHERE a>=2")
            check("SELECT array_agg(ctid) FROM history WHERE a=5")
            check("SELECT ARRAY[tid '(1,1)'] @> ARRAY[tid '(1,1)',tid '(1,1)'], "
                  "ARRAY[NULL::tid] <@ ARRAY[NULL::tid], '{}'::tid[] <@ ARRAY[NULL::tid]")
            check("DO $$ DECLARE n int; BEGIN "
                  "EXECUTE 'SELECT a FROM history ORDER BY a' INTO n; "
                  "RAISE NOTICE 'first %', n; "
                  "EXECUTE 'SELECT a FROM history WHERE false' INTO n; "
                  "RAISE NOTICE 'empty %', n; END $$")
            check("DO $$ DECLARE n int; BEGIN "
                  "FOR n IN EXECUTE 'SELECT a FROM history ORDER BY a' LOOP "
                  "RAISE NOTICE 'value %', n; END LOOP; END $$")
            check("DO $$ DECLARE line text; BEGIN "
                  "FOR line IN EXECUTE 'EXPLAIN (COSTS OFF) SELECT * FROM history' LOOP "
                  "RAISE NOTICE '%', line; END LOOP; END $$")
            check("DO $$ DECLARE n int; BEGIN EXECUTE NULL INTO n; END $$", '22004')
            check("CREATE INDEX history_idx ON history USING brin(a) WITH (pages_per_range=1)")
            check("DO $$ DECLARE line text; BEGIN "
                  "SET enable_bitmapscan=1; SET enable_seqscan=0; "
                  "FOR line IN EXECUTE 'EXPLAIN (COSTS OFF) SELECT * FROM history WHERE a=2' LOOP "
                  "RAISE NOTICE '%', line; END LOOP; "
                  "SET enable_seqscan=1; SET enable_bitmapscan=0; "
                  "FOR line IN EXECUTE 'EXPLAIN (COSTS OFF) SELECT * FROM history WHERE a=2' LOOP "
                  "RAISE NOTICE '%', line; END LOOP; END $$")
            check("SHOW enable_seqscan")
            check("SHOW enable_bitmapscan")
            check("BEGIN")
            check("DO $$ BEGIN SET enable_bitmapscan=on; SET enable_seqscan=off; END $$")
            check("SHOW enable_seqscan")
            check("SHOW enable_bitmapscan")
            check("ROLLBACK")
            check("SHOW enable_seqscan")
            check("SHOW enable_bitmapscan")
            check("DO $$ BEGIN SET enable_seqscan=0; SET enable_bitmapscan='invalid'; END $$", '22023')
            check("SHOW enable_seqscan")
        else:
            check("DO $$ DECLARE r record; ids tid[]; other tid[]; BEGIN "
                  "FOR r IN SELECT a FROM history ORDER BY a LOOP "
                  "EXECUTE format('SELECT array_agg(ctid) FROM history WHERE a >= %s',r.a) INTO ids; "
                  "EXECUTE format('SELECT array_agg(ctid) FROM history WHERE a < %s',r.a) INTO other; "
                  "RAISE NOTICE 'values % % length % contains %',ids,other,array_length(ids,1),ids @> other; "
                  "END LOOP; END $$")
            check("DO $$ DECLARE n int; BEGIN EXECUTE 'SELECT 4' INTO n; "
                  "IF n=4 THEN RAISE WARNING 'ok %', n; END IF; END $$")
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
                        for sql in ["DELETE FROM history RETURNING a", "SELECT 1,2"]:
                            command = f"DO $$ DECLARE n int; BEGIN EXECUTE '{sql}' INTO n; END $$"
                            assert error_code(query(client, command)) == '0A000'
                        assert rows(query(client, "SELECT count(*) FROM history")) == [['3']]
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'Dynamic SELECT observations matched PostgreSQL')
