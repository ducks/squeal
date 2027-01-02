"""Compare column references with PostgreSQL."""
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
            notices = [(e['fields']['S'],e['fields']['M']) for e in events if e['tag']=='N']
            results.append((sql, rows(events), details, notices, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE basis(k int,v text)")
            check("CREATE FUNCTION txt(basis.v%TYPE) RETURNS basis.v%TYPE AS 'SELECT $1' LANGUAGE SQL")
            check("CREATE FUNCTION err(basis.missing%TYPE) RETURNS text AS 'SELECT $1' LANGUAGE SQL", "42703")
            check("SET client_min_messages=warning")
            check("CREATE FUNCTION number_copy(arg basis.k%TYPE) RETURNS basis.k%TYPE AS 'SELECT arg' LANGUAGE SQL")
            check("RESET client_min_messages")
            check("DROP TABLE basis")
        check("SELECT txt('test'),number_copy(5)")
        if restart:
            check("DROP FUNCTION txt(text)")
            check("DROP FUNCTION number_copy(int)")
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
            print(layout, len(actual), 'column reference observations matched PostgreSQL')
