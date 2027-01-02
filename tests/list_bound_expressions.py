"""Compare LIST bound expression with PostgreSQL."""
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
            check("CREATE TABLE ints(i int) PARTITION BY LIST(i)")
            check("CREATE TABLE low PARTITION OF ints FOR VALUES IN ('1')")
            check("CREATE TABLE high PARTITION OF ints FOR VALUES IN ((2+3))")
            check("CREATE TABLE rest PARTITION OF ints DEFAULT")
            check("INSERT INTO ints VALUES(1),(5),(8)")
        for expr,code in [("i","0A000"),("other.i","0A000"),("sum(other)","0A000"),("sum(2)","42803"),("(select 1)","0A000"),("generate_series(3,4)","0A000"),('(2+1) collate "POSIX"',"42804"),("","42601"),("'1'","42P17")]:
            check(f"CREATE TABLE bad PARTITION OF ints FOR VALUES IN ({expr})",code)
        check("CREATE TABLE bad PARTITION OF ints DEFAULT","42P17")
        check("CREATE TABLE bad PARTITION OF ints FOR VALUES FROM (0) TO (4)","42P16")
        check("CREATE TABLE bad PARTITION OF ints FOR VALUES WITH (MODULUS 4, REMAINDER 1)","42P16")
        check("SELECT * FROM low")
        check("SELECT * FROM high")
        check("SELECT * FROM rest")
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
            print(layout, len(actual), 'LIST bound expression observations matched PostgreSQL')
