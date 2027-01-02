"""Compare mixed partition modulus with PostgreSQL."""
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
            check("CREATE TABLE h(k int) PARTITION BY HASH(k)")
            for m,r in [(2,0),(4,1),(8,3),(8,7)]:
                check(f"CREATE TABLE hc{r} PARTITION OF h FOR VALUES WITH (MODULUS {m},REMAINDER {r})")
            check("INSERT INTO h SELECT generate_series(1,80)")
            check("INSERT INTO h VALUES(NULL)")
            check("CREATE TABLE plain(k int)")
        for r in (0,1,3,7):
            check(f"SELECT * FROM hc{r} ORDER BY k")
        for m,r in [(3,1),(6,1),(8,4)]:
            check(f"CREATE TABLE invalid PARTITION OF h FOR VALUES WITH (MODULUS {m}, REMAINDER {r})","42P17")
        check("CREATE TABLE invalid PARTITION OF h DEFAULT","42P16")
        check("CREATE TABLE invalid PARTITION OF plain FOR VALUES WITH (MODULUS 2, REMAINDER 1)","42P17")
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
            print(layout, len(actual), 'mixed partition modulus observations matched PostgreSQL')
