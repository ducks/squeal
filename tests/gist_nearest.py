"""Compare spatial nearest neighbors and restart."""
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
            check("CREATE TABLE marks(b box,p point)")
            check("INSERT INTO marks SELECT box(point(i,i),point(i,i)), point(i,i) "
                  "FROM generate_series(0,1000) i")
            check("INSERT INTO marks VALUES (NULL,NULL)")
            check("CREATE INDEX pkey ON marks USING gist(p)")
            check("CREATE INDEX bkey ON marks USING gist(b)")
            check("VACUUM ANALYZE marks")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        for key in ['p','b']:
            base = "SELECT " + key + " FROM marks WHERE " + key + " <@ box(point(0,0),point(7,7))"
            for order in ["", " ORDER BY " + key + " <-> point(2.11,2.2)",
                          " ORDER BY point(4.1,6.12) <-> " + key]:
                check("EXPLAIN (COSTS OFF) " + base + order)
                check(base + order)
        check("SELECT count(*) FROM marks WHERE p <@ box(point(0,0),point(6,6))")
        check("SELECT (b[0])[0] FROM marks WHERE b <@ box(point(0,0),point(7,7)) ORDER BY 1")
        check("SELECT p FROM marks ORDER BY p <-> point(2.2,2.3) LIMIT 5")
        check("SELECT b FROM marks ORDER BY p <-> point(4.2,1.2) LIMIT 5")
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
            print(layout, len(actual), 'nearest-neighbor observations matched PostgreSQL')
