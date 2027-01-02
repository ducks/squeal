"""Compare GiST storage options and restart."""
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
            check("CREATE TABLE marks(p point)")
            check("INSERT INTO marks SELECT point(i,i) FROM generate_series(0,5000) i")
            check("CREATE INDEX xy ON marks USING gist(p) WITH (buffering=invalid)", "22023")
            check("CREATE INDEX xy ON marks USING gist(p) WITH (fillfactor=9)", "22023")
            check("CREATE INDEX xy ON marks USING gist(p) WITH (buffering=on,fillfactor=50)")
            check("SELECT pg_get_indexdef('xy'::regclass)")
            check("ALTER INDEX xy SET (fillfactor=40)")
            check("REINDEX INDEX xy")
        check("SELECT pg_get_indexdef('xy'::regclass)")
        check("SET enable_seqscan=off")
        check("SELECT count(*) FROM marks WHERE p <@ box(point(0,0),point(52,52))")
        check("SELECT p FROM marks ORDER BY p <-> point(12.2,12.2) LIMIT 4")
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
            print(layout, len(actual), 'GiST option observations matched PostgreSQL')
