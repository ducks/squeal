"""Check bpchar pattern matching and padding."""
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

        if not restart:
            check('CREATE TABLE labels (id int, a text COLLATE "C", b char(5))')
            check("INSERT INTO labels VALUES (1,'foo','foo'), (2,'foo ','FOO'),"
                  "(3,'foo%','foo%'), (4,NULL,NULL), (5,'fool','fool')")
            check("CREATE INDEX label_key ON labels(a bpchar_ops)")
        check("SELECT pg_get_indexdef('label_key'::regclass)")
        check("SET enable_bitmapscan=off")
        check("SET enable_indexscan=off")
        check("SELECT id,a::bpchar,b FROM labels ORDER BY id")
        for expr in ["a LIKE 'foo'", "a::bpchar LIKE 'foo'", "a::bpchar LIKE 'foo%'",
                     "b LIKE 'foo'", "b ILIKE 'foo__'", "b LIKE 'foo%'",
                     "a::bpchar LIKE 'foo\\%'", "a::bpchar = 'foo'::bpchar"]:
            check(f"SELECT id FROM labels WHERE {expr} ORDER BY id")
        for expr in ["a LIKE 'foo'", "a::bpchar LIKE 'foo%'"]:
            check("EXPLAIN (COSTS OFF) SELECT * FROM labels WHERE "+expr)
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
            print(layout, len(actual), 'bpchar LIKE observations matched PostgreSQL')
