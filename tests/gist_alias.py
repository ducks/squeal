"""Check gist alias."""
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
            check("CREATE ACCESS METHOD geo_alias TYPE INDEX HANDLER gisthandler")
            check("CREATE TABLE boxes(b box)")
            check("INSERT INTO boxes VALUES ('(1,2),(3,4)'), ('(5,6),(7,8)'), (NULL)")
            check("CREATE INDEX areas ON boxes USING geo_alias(b)","42704")
            check("CREATE OPERATOR CLASS shape_ops DEFAULT FOR TYPE box USING geo_alias AS OPERATOR 12 |&>, OPERATOR 11 |>>, OPERATOR 10 <<|, OPERATOR 9 &<|, OPERATOR 8 <@, OPERATOR 7 @>, OPERATOR 6 ~=, OPERATOR 5 >>, OPERATOR 4 &>, OPERATOR 3 &&, OPERATOR 2 &<, OPERATOR 1 <<, FUNCTION 1 gist_box_consistent(internal,box,int2,oid,internal), FUNCTION 2 gist_box_union(internal,internal), FUNCTION 5 gist_box_penalty(internal,internal,internal), FUNCTION 6 gist_box_picksplit(internal,internal), FUNCTION 7 gist_box_same(box,box,internal)")
            check("CREATE INDEX areas ON boxes USING geo_alias(b)")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SELECT * FROM boxes WHERE b && '(0,0),(3,4)'::box")
        check("SELECT count(*) FROM boxes WHERE b IS NULL")
        check("SELECT amname FROM pg_am a JOIN pg_class c ON a.oid=c.relam WHERE c.relname='areas'")
        check("DROP ACCESS METHOD geo_alias","2BP01")
        if restart:
            check("DROP INDEX areas")
            check("DROP ACCESS METHOD geo_alias")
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
            print(layout, len(actual), 'gist alias observations matched PostgreSQL')
