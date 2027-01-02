"""Check hash partition attachment."""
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
            check("CREATE TABLE bins(k int) PARTITION BY HASH(k)")
            check("CREATE TABLE even_bin PARTITION OF bins FOR VALUES WITH (MODULUS 2,REMAINDER 0)")
            check("CREATE TABLE odd_bin(k int)")
            check("INSERT INTO odd_bin SELECT generate_series(1,10)")
            attach = "ALTER TABLE bins ATTACH PARTITION odd_bin FOR VALUES WITH (MODULUS 2,REMAINDER 1)"
            check(attach,"23514")
            check("DELETE FROM odd_bin")
            check(attach)
            check("INSERT INTO bins SELECT generate_series(1,30)")
        check("SELECT k FROM even_bin ORDER BY k")
        check("SELECT k FROM odd_bin ORDER BY k")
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
            print(layout, len(actual), 'hash attach observations matched PostgreSQL')
