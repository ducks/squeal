"""Compare partition key comparator with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE TABLE pairs(x int,y int) PARTITION BY RANGE(x,(y+1))")
            check("CREATE TABLE early PARTITION OF pairs FOR VALUES FROM (0,minvalue) TO (0,maxvalue)")
            check("CREATE TABLE late PARTITION OF pairs FOR VALUES FROM (1,4) TO (1,7)")
            check("CREATE TABLE tags(s varchar) PARTITION BY HASH(s)")
            for r in range(4):
                check(f"CREATE TABLE bucket{r} PARTITION OF tags FOR VALUES WITH (MODULUS 4, REMAINDER {r})")
            check("INSERT INTO tags VALUES('x'),('aba'),('î'),('Yo'),('abc'), (NULL)")
        for lower,upper in [("0,minvalue","0,5"),("1,2","1,6"),("1,5","1,8")]:
            check(f"CREATE TABLE invalid PARTITION OF pairs FOR VALUES FROM ({lower}) TO ({upper})","42P17")
        for r in range(4):
            check(f"SELECT * FROM bucket{r} ORDER BY s")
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
            print(layout, len(actual), 'partition key comparator observations matched PostgreSQL')
