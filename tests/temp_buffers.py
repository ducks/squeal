"""Check temporary buffer actions."""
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
            details = [(e['fields']['M'], e['fields'].get('P'), e['fields'].get('H')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        check("SHOW temp_buffers")
        check("SELECT current_setting('block_size')")
        check("SET temp_buffers = 99", "22023")
        check("SET temp_buffers = '2MB'")
        check("SHOW temp_buffers")
        check("BEGIN")
        check("SET LOCAL temp_buffers = 128")
        check("SELECT current_setting('temp_buffers')")
        check("ROLLBACK")
        check("SHOW temp_buffers")
        check("SET temp_buffers = 100")
        check("CREATE TEMP TABLE buf(i int)")
        check("INSERT INTO buf VALUES(1)")
        check("SET temp_buffers = 100")
        check("SET temp_buffers = 110", "22023")
        check("SHOW temp_buffers")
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
            print(layout, len(actual), 'temporary buffer observations matched PostgreSQL')
