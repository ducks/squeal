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
        for i in [0,1]:
            sql = ("SELECT p FROM (VALUES (box(point(0,0),point(7,7))),"
                   "(box(point(24,24),point(32,32))), (box(point(19,19),point(19,19)))) AS v(area) "
                   "CROSS JOIN LATERAL (SELECT p FROM marks WHERE p <@ area "
                   f"ORDER BY p <-> area[{i}] LIMIT 3) inner_rows")
            check("EXPLAIN (COSTS OFF) " + sql)
            check(sql)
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
            print(layout, len(actual), 'lateral spatial observations matched PostgreSQL')
