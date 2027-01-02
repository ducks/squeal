"""Compare GiST numrange indexing and restart."""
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
            check("CREATE TABLE segments(ip inet, r numrange)")
            check("INSERT INTO segments VALUES ('::1',numrange(repeat('7',200)::numeric,repeat('8',200)::numeric)), ('::2',NULL),('::3','empty'),('::4','[2,7]')")
            check("INSERT INTO segments VALUES " + ",".join(
                f"('::6','[{i},{i + 1})')" for i in range(20, 68)))
            check("CREATE INDEX seg_index ON segments USING gist(ip inet_ops,r)")
            check("INSERT INTO segments VALUES ('::5','(7,9)')")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        sql="SELECT lower(r)=repeat('7',200)::numeric AS lower_ok, upper(r)=repeat('8',200)::numeric AS upper_ok FROM segments WHERE r && numrange(null,null)"
        check("EXPLAIN (COSTS OFF) "+sql)
        check(sql+" ORDER BY 1")
        check("SELECT r FROM segments WHERE r && '[51,52)'")
        check("SELECT ip FROM segments WHERE r && '[4,7]'")
        if restart:
            check("DROP TABLE segments")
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
            print(layout, len(actual), 'numrange observations matched PostgreSQL')
