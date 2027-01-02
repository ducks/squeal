"""Compare widening series projections with PostgreSQL."""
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
                       if e['tag'] == 'E' and code in ('0A000', '23514')]
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check("CREATE TABLE widened(a bigint,b bigint,c bigint,d bigint)")
            check("INSERT INTO widened SELECT i,1,2,3 FROM generate_series(1,12000) s(i)")
            check("ALTER TABLE widened ADD PRIMARY KEY(a,b,c,d)")
            check("DELETE FROM widened WHERE a < 11990")
            check("VACUUM widened")
            check("INSERT INTO widened SELECT i,1,2,3 FROM generate_series(1,5) s(i)")
            check("CREATE TABLE converted(a int,b bigint)")
            check("INSERT INTO converted SELECT i::smallint, i::smallint FROM generate_series(1,8) s(i)")
            check("INSERT INTO converted SELECT i,1 FROM generate_series(2147483647::bigint,2147483648::bigint) s(i)", "22003")
        check("SELECT * FROM converted ORDER BY a")
        check("SELECT * FROM widened ORDER BY a")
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
            print(layout, len(actual), 'widening series observations matched PostgreSQL')
