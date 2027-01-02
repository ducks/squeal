"""Compare integer implication with PostgreSQL."""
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
            check("CREATE TABLE items(a bigint,b bigint)")
            check("CREATE UNIQUE INDEX positive ON items(b) WHERE coalesce(a,1)>0")
            check("INSERT INTO items VALUES(1,2),(0,2)")
        insert = "INSERT INTO items VALUES(1,2) ON CONFLICT(b) WHERE "
        for condition in ("coalesce(a,1)>0","coalesce(a,1)>1","coalesce(a,1)>=2","coalesce(a,1)=7"):
            check(insert + condition + " DO NOTHING RETURNING *")
        for condition in ("coalesce(a,1)>=0","coalesce(a,1)<0","coalesce(a,2)>1","b>0"):
            check(insert + condition + " DO NOTHING", "42P10")
        if restart:
            check("DROP INDEX positive")
            check("CREATE UNIQUE INDEX negative ON items(b) WHERE a<=0")
            check(insert + "a<0 DO NOTHING RETURNING *")
            check(insert + "a<=1 DO NOTHING", "42P10")
            check("SELECT * FROM items ORDER BY a")
            check("DROP TABLE items")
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
            print(layout, len(actual), 'integer implication observations matched PostgreSQL')
