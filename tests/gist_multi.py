"""Compare GiST multicolumn indexing and restart."""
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
            check("CREATE TABLE marks(i int,p point,b box,c circle)")
            check("INSERT INTO marks SELECT i,point(i,i),box(point(i,i),point(i,i)),"
                  "circle(point(i,i),1) FROM generate_series(0,1000) i")
            check("CREATE INDEX coords ON marks USING gist(p,c,b)")
            check("INSERT INTO marks VALUES (1001,point(3,3),NULL,NULL)")
        check("SELECT indnatts, indnkeyatts, indkey, pg_get_indexdef(indexrelid) "
              "FROM pg_index WHERE indexrelid='coords'::regclass")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("EXPLAIN (COSTS OFF) SELECT p,c FROM marks WHERE p <@ box(point(0,0),point(4,4))")
        check("SELECT i FROM marks WHERE p <@ box(point(0,0),point(4,4)) ORDER BY i")
        check("SELECT i FROM marks WHERE b <@ box(point(2,2),point(5,5)) ORDER BY i")
        check("SELECT i FROM marks WHERE p <@ box(point(0,0),point(4,4)) "
              "AND b <@ box(point(2,2),point(5,5)) ORDER BY i")
        if restart:
            check("DROP TABLE marks")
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
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'multicolumn observations matched PostgreSQL')
