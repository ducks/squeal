"""Check posting sort memory settings."""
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
            check("SHOW maintenance_work_mem")
            check("SET maintenance_work_mem=63","22023")
            check("SET maintenance_work_mem=64")
            check("SHOW maintenance_work_mem")
            check("BEGIN")
            check("SET LOCAL maintenance_work_mem='1GB'")
            check("SHOW maintenance_work_mem")
            check("ROLLBACK")
            check("SHOW maintenance_work_mem")
            check("CREATE TABLE samples(a int)")
            check("INSERT INTO samples SELECT i FROM generate_series(1,10000) i")
            check("CREATE INDEX tight ON samples USING hash (a)")
            check("SELECT count(*) FROM samples WHERE a=3210")
            check("DROP INDEX tight")
            check("RESET maintenance_work_mem")
            check("SHOW maintenance_work_mem")
            check("CREATE INDEX roomy ON samples USING hash (a)")
            check("CREATE TABLE lists(b int[])")
            check("INSERT INTO lists VALUES ('{2,3}'),('{2}'),('{}')")
            check("CREATE INDEX list_keys ON lists USING gin (b)")
        check("SET enable_seqscan=off")
        check("SELECT count(*) FROM samples WHERE a=3210")
        check("SELECT count(*) FROM lists WHERE b @> '{2}'")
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
            print(layout, len(actual), 'index sort memory observations matched PostgreSQL')
