"""Compare large object pages with PostgreSQL."""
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
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("SELECT lo_create(42)")
            check("SELECT lo_create(42)", "23505")
            check("SELECT lo_from_bytea(43,decode('61626300fe','hex'))")
            check("CREATE TABLE handles(id oid)")
            check("INSERT INTO handles SELECT lo_creat(42)")
            check("INSERT INTO handles SELECT lo_from_bytea(0,lo_get(43))")
        check("SELECT lo_get(42),lo_get(43)")
        check("SELECT lo_get(id) FROM handles ORDER BY id")
        check("BEGIN")
        check("SELECT lo_unlink(43)")
        check("SELECT lo_get(43)", "42704")
        check("ROLLBACK")
        check("SELECT lo_get(43)")
        if restart:
            check("SELECT lo_unlink(id) FROM handles")
            check("SELECT lo_unlink(42),lo_unlink(43)")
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
            print(layout, len(actual), 'large object page observations matched PostgreSQL')
