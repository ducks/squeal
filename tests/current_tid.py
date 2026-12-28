"""Compare current tuple lookup, view resolution and update chains."""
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
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        if not restart:
            check("CREATE TABLE tracked (a int)")
            check("CREATE VIEW locations AS SELECT ctid,a FROM tracked")
            check("CREATE VIEW ordinary AS SELECT a FROM tracked")
            check("CREATE VIEW incorrect AS SELECT 1 AS ctid")
            check("CREATE INDEX tracked_id ON tracked (a)")
            check("CREATE SEQUENCE tracked_sequence")
            check("CREATE TABLE split(a int) PARTITION BY RANGE (a)")
            check("CREATE MATERIALIZED VIEW copies AS SELECT a FROM tracked")
            check("SELECT currtid2('locations','(0,1)')", '22023')
            check("SELECT currtid2('copies','(0,1)')", '22023')
            check("INSERT INTO tracked VALUES(11),(22)")
            check("REFRESH MATERIALIZED VIEW copies")
            check("UPDATE tracked SET a=a+1 WHERE a=11")
            check("UPDATE tracked SET a=a+1 WHERE a=12")
        check("SELECT currtid2('public.tracked','(0,1)'),currtid2('tracked','(0,3)')")
        check("SELECT currtid2('locations','(0,1)'),currtid2('tracked','(0,2)')")
        check("SELECT currtid2('tracked_sequence','(0,1)'),currtid2('copies','(0,1)')")
        check("SELECT currtid2('tracked','(0,200)'),currtid2('missing',NULL)")
        check("SELECT currtid2('tracked','(0,0)')", '22023')
        check("SELECT currtid2('tracked','(42,3)')", '22023')
        check("SELECT currtid2('ordinary','(0,1)')", '0A000')
        check("SELECT currtid2('incorrect','(0,1)')", '0A000')
        check("SELECT currtid2('split','(0,1)')", '0A000')
        check("SELECT currtid2('tracked_id','(0,1)')", '42809')
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-currtid-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'current TID observations matched PostgreSQL')
