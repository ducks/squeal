"""Compare dynamic SELECT execution, settings and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            fields = [(f['name'], f['oid']) for e in events if e['tag'] == 'T'
                      for f in e['columns']]
            records.append((sql, fields if code is None else [], rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("""CREATE FUNCTION collect_text(stmt text) RETURNS SETOF text
                  LANGUAGE plpgsql AS $$
                  BEGIN SET enable_seqscan=off; SET enable_bitmapscan=on;
                  RETURN QUERY EXECUTE stmt; END; $$""")
            check("""CREATE FUNCTION measure(stmt text) RETURNS TABLE(line json)
                  LANGUAGE plpgsql AS $$
                  BEGIN SET enable_seqscan=off; SET enable_bitmapscan=on;
                  RETURN QUERY EXECUTE 'EXPLAIN (ANALYZE, FORMAT json) ' || stmt; END; $$""")
            check("CREATE TABLE words(id int, label text)")
            check("INSERT INTO words VALUES (1,'a'),(2,'b'),(3,'c')")
        check("BEGIN")
        check("SELECT result FROM collect_text('SELECT label FROM words ORDER BY id') result")
        check("SHOW enable_seqscan")
        check("ROLLBACK")
        check("SHOW enable_seqscan")
        check("""SELECT query, res FROM (VALUES ('id=1'),('id>1')) q(query),
                 LATERAL collect_text('select label from words where ' || query) res
                 ORDER BY query,res""")
        check("SHOW enable_seqscan")
        check("CREATE TEMP TABLE tags(i int[], j int[])")
        check("INSERT INTO tags VALUES ('{1,2}','{2,3}'),('{}',NULL)")
        check("""SELECT res FROM collect_text($$SELECT string_agg((i,j)::text,' ')
                  FROM tags WHERE i @> '{}'$$) res""")
        check("CREATE INDEX tags_idx ON tags USING gin(i,j)")
        check("""SELECT query, js->0->'Plan'->'Plans'->0->'Actual Rows' AS hits,
                    js->0->'Plan'->'Rows Removed by Index Recheck' AS dropped
                    FROM (VALUES ($$i @> '{}'$$),($$j @> '{2}'$$),($$j @> '{4}'$$)) q(query),
                    LATERAL measure('SELECT * FROM tags WHERE ' || query) js""")
        check("SELECT result FROM collect_text('SELECT id FROM words') result", "42804")
        if restart:
            check("DROP FUNCTION measure(text)")
            check("DROP FUNCTION collect_text(text)")
            check("DROP TABLE words")
    return records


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
                    if not restart:
                        with closing(NamedClient(server.port)) as client:
                            for stmt in ["DELETE FROM words", "SELECT label FROM words; DROP TABLE words",
                                         "SELECT * FROM collect_text(NULL)"]:
                                events = query(client, "SELECT * FROM collect_text($$" + stmt + "$$)")
                                assert error_code(events), stmt
                            assert rows(query(client, "SELECT count(*) FROM words")) == [["3"]]
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'dynamic SELECT observations matched PostgreSQL')
