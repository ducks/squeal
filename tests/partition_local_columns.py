"""Compare partition local columns with PostgreSQL."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields'].get('P')) for e in events
                       if e['tag'] == 'E']
            results.append((sql, rows(events), details, [e['command'] for e in events if e['tag'] == 'C']))


        if not restart:
            check("CREATE TABLE root(a text,b int NOT NULL DEFAULT 0, CONSTRAINT ok CHECK(length(a)>0)) PARTITION BY LIST(a)")
            check("CREATE TABLE bad PARTITION OF root(b NOT NULL,b DEFAULT 1) FOR VALUES IN ('x')","42701")
            check("CREATE TABLE bad PARTITION OF root(y DEFAULT 1) FOR VALUES IN ('x')","42703")
            check("CREATE TABLE leaf PARTITION OF root (b NOT NULL DEFAULT 1,CONSTRAINT ok CHECK(length(a)>0),CONSTRAINT nonneg CHECK(b>=0)) FOR VALUES IN ('x')")
            check("CREATE TABLE nested PARTITION OF root(b WITH OPTIONS DEFAULT 2) FOR VALUES IN ('n') PARTITION BY RANGE((b))")
            check("CREATE TABLE inner_leaf PARTITION OF nested FOR VALUES FROM (1) TO (4)")
            check("INSERT INTO nested(a) VALUES ('n')")
            check("CREATE TABLE other PARTITION OF root (b WITH OPTIONS DEFAULT 2) DEFAULT")
            check("INSERT INTO root(a) VALUES('x'),('y')")
            check("INSERT INTO leaf(a) VALUES('x')")
            check("INSERT INTO other(a) VALUES('y')")
        check("SELECT conname,conislocal,coninhcount FROM pg_constraint WHERE conrelid='leaf'::regclass ORDER BY coninhcount DESC,conname")
        check("SELECT attname,attislocal,attinhcount FROM pg_attribute WHERE attrelid='leaf'::regclass AND attnum>0 ORDER BY attnum")
        check("SELECT * FROM root ORDER BY a,b")
        check("INSERT INTO leaf VALUES('x',-1)", "23514")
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
            print(layout, len(actual), 'partition local columns observations matched PostgreSQL')
