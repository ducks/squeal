"""Compare RANGE bound expression with PostgreSQL."""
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
            check("CREATE TABLE dates(d date) PARTITION BY RANGE(d)")
            check("CREATE TABLE tally(i int) PARTITION BY RANGE(i)")
            check("CREATE TABLE span PARTITION OF tally FOR VALUES FROM ((2+3)) TO ((4*3))")
            check("INSERT INTO tally VALUES (5),(11)")
        for expr,code in [("d","0A000"),("other.d","0A000"),("max(x)","0A000"),("max('2001-02-03'::date)","42803"),("(select 1)","0A000"),("generate_series(3,4)","0A000"),("null","42P17")]:
            check(f"CREATE TABLE bad PARTITION OF dates FOR VALUES FROM ({expr}) TO ('2001-10-01')",code)
        for clause in ["FROM ('a',1) TO ('b')","FROM ('a') TO ('b',1)","IN ('a')","WITH (MODULUS 10,REMAINDER 1)"]:
            check(f"CREATE TABLE bad PARTITION OF dates FOR VALUES {clause}","42P16")
        check("SELECT * FROM span ORDER BY i")
        check("INSERT INTO tally VALUES (12)", "23514")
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
            print(layout, len(actual), 'RANGE bound expression observations matched PostgreSQL')
