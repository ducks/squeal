"""Check typed array transition functions before and after restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            messages = [tuple(e["fields"].get(k) for k in "C")
                        for e in events if e["tag"] in ("E", "N")]
            results.append((sql, rows(events), messages))

        if not restart:
            check("CREATE TYPE pair AS (code integer, seq integer, detail text)")
            for name, strict in [('push_pair', 'STRICT'), ('push_nullable', '')]:
                check(f"""CREATE FUNCTION {name}(pair[], integer, integer, text) RETURNS pair[]
                          AS 'SELECT array_append($1, ROW($2,$3,$4)::pair)'
                          LANGUAGE sql {strict} IMMUTABLE""")
        check("SELECT push_pair('{}', 1, 2, 'one')")
        check("SELECT push_pair(push_pair('{}', 1, 2, 'one'), 3, 4, 'hello, world')")
        check("SELECT push_pair(NULL,1,2,'one')")
        check("SELECT push_nullable(NULL, 1, NULL, 'null')")
        check("SELECT push_nullable('{}', NULL, 2, 'a\"b')")
        check("SELECT array_append('{}'::pair[], ROW(7, 9, 'seven')::pair)")
        check("SELECT array_append(ARRAY[1, 2], 3)")
        check("SELECT array_append('[0:1]={1,2}'::integer[], NULL)")
        check("SELECT array_append(ARRAY[[1],[2]], 3)", "22000")
        check("SELECT ARRAY[ROW(4, 5, 'ab')::pair]")
        check("DROP TYPE pair", "2BP01")
        if restart:
            check("DROP TYPE pair CASCADE")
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
            print(layout, len(actual), 'composite array observations matched PostgreSQL')
