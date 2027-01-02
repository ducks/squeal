"""Check invalid USING."""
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
            details = [(e['fields']['M'], e['fields'].get('P')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TABLE data(a int)")
            check("INSERT INTO data VALUES(1),(2)")
            check("SELECT INTO empty_projection FROM data")
        check("SELECT count(*) FROM empty_projection")
        check("SELECT INTO copied USING heap FROM data", "42601")
        check("SELECT a INTO TABLE copied using heap FROM data", "42601")
        check("CREATE SEQUENCE nextid USING heap", "42601")
        check("CREATE VIEW alias USING heap AS SELECT * FROM data", "42601")
        check("SELECT relname FROM pg_class WHERE relname IN ('copied','alias','nextid')")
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
            print(layout, len(actual), 'invalid USING observations matched PostgreSQL')
