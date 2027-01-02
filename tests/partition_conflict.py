"""Compare routed ON CONFLICT with PostgreSQL."""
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

        scan = "SELECT tableoid::regclass,* FROM root ORDER BY a"
        update = " ON CONFLICT(a) DO UPDATE SET b=excluded.b"
        if not restart:
            check("CREATE TABLE root(a int PRIMARY KEY,b text) PARTITION BY RANGE(a)")
            check("CREATE TABLE branch PARTITION OF root FOR VALUES FROM (0) TO (10) PARTITION BY RANGE(a)")
            check("CREATE TABLE low PARTITION OF branch FOR VALUES FROM (0) TO (5)")
            check("CREATE TABLE high PARTITION OF branch FOR VALUES FROM (5) TO (10)")
            check("INSERT INTO root VALUES(1,'one'),(6,'six') ON CONFLICT DO NOTHING RETURNING *")
            check("INSERT INTO root VALUES(1,'skip') ON CONFLICT(a) DO NOTHING RETURNING *")
            check("INSERT INTO branch VALUES(1,'uno')" + update + " RETURNING *")
            check("INSERT INTO root VALUES(1,'eins'),(6,'sechs')" + update + " RETURNING a,b")
            check("INSERT INTO root VALUES(1,'bad'),(1,'again')" + update, "21000")
            check("INSERT INTO root VALUES(2,'two'),(2,'again')" + update, "21000")
            check("INSERT INTO root VALUES(1,'ok'),(12,'bad')" + update, "23514")
            check("INSERT INTO root VALUES(1,'skip')" + update + " WHERE root.b='uno' RETURNING *")
            check("INSERT INTO root AS t VALUES(1,'un')" + update + " WHERE t.b='eins' RETURNING *")
            check("INSERT INTO root VALUES(2,'two') ON CONFLICT(b) DO NOTHING", "42P10")
            check("BEGIN")
            check("INSERT INTO root VALUES(3,'three'),(6,'bad')" + update)
            check("ROLLBACK")
        check(scan)
        if restart:
            check("INSERT INTO branch VALUES(6,'updated')" + update + " RETURNING *")
            check("INSERT INTO low VALUES(1,'direct')" + update + " RETURNING *")
            check(scan)
            check("DROP TABLE root")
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
            print(layout, len(actual), 'routed ON CONFLICT observations matched PostgreSQL')
