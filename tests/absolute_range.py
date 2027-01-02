"""Compare absolute-value RANGE keys with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events
                       if e['tag'] == 'E' and code in ('23514', '23502')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        scan = "SELECT tableoid::regclass,* FROM coordinates ORDER BY a,b,c"
        if not restart:
            check("CREATE TABLE coordinates(a int,b int,c int) PARTITION BY RANGE(a,abs(b),c)")
            check("CREATE TABLE bad PARTITION OF coordinates FOR VALUES FROM (MINVALUE,0,0) TO (1,2,3)", "42804")
            check("CREATE TABLE bad PARTITION OF coordinates FOR VALUES FROM (1,2,3) TO (2,MAXVALUE,MINVALUE)", "42804")
            check("CREATE TABLE low PARTITION OF coordinates FOR VALUES FROM (MINVALUE,MINVALUE,MINVALUE) TO (1,MAXVALUE,MAXVALUE)")
            check("CREATE TABLE mid PARTITION OF coordinates FOR VALUES FROM (2,1,MINVALUE) TO (10,5,10)")
            check("CREATE TABLE high(c int,b int,a int)")
            check("ALTER TABLE coordinates ATTACH PARTITION high FOR VALUES FROM (10,6,MINVALUE) TO (10,MAXVALUE,MAXVALUE)")
            check("INSERT INTO coordinates VALUES (0,-2,3),(2,-1,0),(10,-5,9),(10,-6,7)")
            check("INSERT INTO high VALUES (1,-7,10)")
            check("INSERT INTO high VALUES (1,-5,10)","23514")
            check("INSERT INTO coordinates VALUES (NULL,NULL,NULL)","23514")
            check("INSERT INTO coordinates VALUES (10,-5,10)","23514")
            check("INSERT INTO coordinates VALUES (10,-2147483648,11)","22003")
            check("CREATE TABLE sizes(n int) PARTITION BY RANGE(abs(n))")
            check("CREATE TABLE small PARTITION OF sizes FOR VALUES FROM (0) TO (10)")
            check("INSERT INTO sizes VALUES (-4),(3)")
            check("INSERT INTO sizes VALUES (-10)", "23514")
        check(scan)
        check("SELECT pg_get_partkeydef('coordinates'::regclass)")
        check("SELECT pg_get_partition_constraintdef('high'::regclass)")
        check("SELECT pg_get_partition_constraintdef('small'::regclass)")
        if restart:
            check("INSERT INTO coordinates VALUES (11,-10,2)", "23514")
            check("INSERT INTO sizes VALUES (-8)")
            check("SELECT * FROM sizes ORDER BY n")
            check("DROP TABLE sizes,coordinates")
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
            print(layout, len(actual), 'absolute RANGE observations matched PostgreSQL')
