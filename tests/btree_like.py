"""Check B-tree pattern scans."""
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
            check("CREATE INDEX label_key ON labels(a bpchar_ops)")
            check("INSERT INTO labels VALUES (1,'foo','foo'), (2,'foo ','FOO'),"
                  "(3,'foo%','foo%'), (4,NULL,NULL), (5,'fool','fool')")
        for pattern in ["foo", "foo%", "foo ", r"foo\%", "f_o%"]:
            sql = f"SELECT * FROM labels WHERE a::bpchar LIKE '{pattern}'"
            if pattern in ("foo", "foo%"):
                check("EXPLAIN (COSTS OFF) "+sql)
            check(sql+" ORDER BY id")
        check("SET enable_seqscan=off")
        for bitmap in (False, True):
            check(f"SET enable_bitmapscan={bitmap}")
            check(f"SET enable_indexscan={not bitmap}")
            for pattern in [r"LIKE 'pg\_get%functiondef'", "ILIKE '00%foo'", "ILIKE 'ri%foo'"]:
                sql = "SELECT proname FROM pg_proc WHERE proname "+pattern+" ORDER BY 1"
                check("EXPLAIN (COSTS OFF) "+sql)
                check(sql)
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
            print(layout, len(actual), 'B-tree LIKE observations matched PostgreSQL')
