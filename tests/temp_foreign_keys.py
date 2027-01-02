"""Check temporary foreign key actions."""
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

        check("BEGIN")
        check("CREATE TEMP TABLE master(id int PRIMARY KEY)")
        check("CREATE TEMP TABLE detail(id int REFERENCES master) ON COMMIT DELETE ROWS")
        check("INSERT INTO master VALUES (10)")
        check("INSERT INTO detail VALUES (10), (NULL)")
        check("SELECT * FROM detail ORDER BY id")
        check("COMMIT")
        check("SELECT * FROM master")
        check("SELECT * FROM detail")
        check("INSERT INTO detail VALUES (15)", "23503")
        check("BEGIN")
        check("CREATE TEMP TABLE obsolete(id int PRIMARY KEY) ON COMMIT DELETE ROWS")
        check("CREATE TEMP TABLE retained(id int REFERENCES obsolete)")
        check("INSERT INTO master VALUES (20)")
        check("COMMIT", "0A000")
        check("SELECT * FROM master")
        check("SELECT * FROM retained", "42P01")
        check("BEGIN")
        check("CREATE TEMP TABLE obsolete(id int PRIMARY KEY) ON COMMIT DELETE ROWS")
        check("CREATE TEMP TABLE paired(id int REFERENCES pg_temp.obsolete) ON COMMIT DELETE ROWS")
        check("INSERT INTO obsolete VALUES (4)")
        check("INSERT INTO paired VALUES (4)")
        check("COMMIT")
        check("SELECT * FROM paired")
        check("SELECT * FROM obsolete")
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
            print(layout, len(actual), 'temporary foreign key observations matched PostgreSQL')
