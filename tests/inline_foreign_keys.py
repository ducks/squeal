"""Compare inline enum and integer references with PostgreSQL across process restarts."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            errors = [tuple(e['fields'].get(k) for k in 'CMDn') for e in events
                      if e['tag'] == 'E' and code in ('23503', '42804')]
            tags = [e['command'] for e in events if e['tag'] == 'C']
            results.append((sql, code, tags, rows(events), errors))

        if not restarted:
            check("CREATE TYPE mood AS ENUM ('ok','sad')")
            check("CREATE TYPE other AS ENUM ('ok','sad')")
            check("CREATE TABLE parent (id mood PRIMARY KEY)")
            check("CREATE TABLE child (p mood REFERENCES parent)")
            check("CREATE TABLE invalid (p other REFERENCES parent)", "42804")
            check("CREATE TABLE invalid (i integer)")
            check("CREATE TABLE missing_key (i integer REFERENCES invalid)", "42704")
            check("CREATE TABLE tree (id int PRIMARY KEY, p int CONSTRAINT link REFERENCES tree(id))")
            check("INSERT INTO tree VALUES (2,1),(1,NULL)")
            check("DELETE FROM tree WHERE id=1", "23503")
            check("INSERT INTO parent VALUES ('ok')")
            check("INSERT INTO child VALUES ('ok'),(NULL)")
            check("INSERT INTO child VALUES ('sad')", "23503")
            check("DELETE FROM parent", "23503")
            check("UPDATE parent SET id='sad'", "23503")
            check("ALTER TYPE mood RENAME VALUE 'ok' TO 'great'")
        check("SELECT conname FROM pg_constraint WHERE conrelid='child'::regclass AND contype='f'")
        check("SELECT p FROM child ORDER BY p")
        check("INSERT INTO child VALUES ('sad')", "23503")
        check("DELETE FROM parent", "23503")
        check("BEGIN")
        check("DELETE FROM child")
        check("DELETE FROM parent")
        check("ROLLBACK")
        check("SELECT id FROM parent")
    return results


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-inline-foreign-keys-') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restarted=True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                root = base / f'{layout}-{checkpoint}'
                actual = []
                for restarted in [False, True]:
                    server = Server(root, base, layout=layout, checkpoint=checkpoint)
                    try:
                        actual.extend(observe(server.port, restarted))
                    finally:
                        server.kill()
                for left, right in zip(expected, actual, strict=True):
                    assert left == right, (layout, checkpoint, left, right)
    return dict(comparisons=len(expected), restart_cases=4, upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
