"""Check indexed integer quotients."""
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
            check("CREATE TABLE ratios(k int)")
            check("INSERT INTO ratios VALUES (2),(3),(-4),(0),(NULL),(NULL)")
            check("CREATE UNIQUE INDEX ratios_key ON ratios ((12 / k))","22012")
            check("CREATE UNIQUE INDEX ratios_key ON ratios ((12 / k)) WHERE k <> 0")
            check("CREATE TABLE all_ratios(k int)")
            check("CREATE UNIQUE INDEX all_ratios_key ON all_ratios ((12 / k))")
        check("SELECT pg_get_indexdef('all_ratios_key'::regclass)")
        check("INSERT INTO ratios VALUES (0),(NULL)")
        check("INSERT INTO ratios VALUES (2)","23505")
        check("INSERT INTO all_ratios VALUES (0)","22012")
        check("INSERT INTO all_ratios VALUES (7),(8)","23505")
        check("SELECT count(*) FROM all_ratios")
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
            print(layout, len(actual), 'integer division observations matched PostgreSQL')
