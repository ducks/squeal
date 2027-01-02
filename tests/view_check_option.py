"""Compare view check options with PostgreSQL."""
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
            check("CREATE TABLE base(a int PRIMARY KEY,b text)")
            for suffix in ("LOCAL", "CASCADED", ""):
                check("CREATE OR REPLACE VIEW items AS SELECT * FROM base WITH " + suffix + " CHECK OPTION")
                check("INSERT INTO items VALUES(1,'" + suffix + "') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("CREATE VIEW local_view AS SELECT a,b FROM base WITH LOCAL CHECK OPTION")
            check("INSERT INTO local_view VALUES(2,'local') RETURNING *")
            check("CREATE VIEW rejected AS SELECT DISTINCT a,b FROM base WITH CHECK OPTION", "0A000")
        check("SELECT * FROM items ORDER BY a")
        if restart:
            check("INSERT INTO items VALUES(1,'updated') ON CONFLICT(a) DO UPDATE SET b=excluded.b RETURNING *")
            check("INSERT INTO local_view VALUES(2,'other') ON CONFLICT(a) DO NOTHING RETURNING *")
            check("DROP VIEW local_view")
            check("DROP VIEW items")
            check("DROP TABLE base")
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
            print(layout, len(actual), 'view check option observations matched PostgreSQL')
