"""Compare bytewise text operators."""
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
            check("CREATE TABLE names(id int, name text, short varchar(10))")
            check("INSERT INTO names VALUES (1,'abc','b'),(2,'abc ','abc'),"
                  "(3,'abC','a'),(4,'ábc','c'),(5,NULL,NULL)")
            check("CREATE INDEX names_idx ON names(name,id,name text_pattern_ops)")
        check("SET enable_seqscan=off")
        check("SET enable_indexscan=off")
        check("SET enable_indexonlyscan=off")
        sql = "SELECT count(*) FROM names WHERE name BETWEEN 'a' AND 'z' AND id < 4 AND name ~<~ 'abc '"
        check("EXPLAIN (COSTS OFF) "+sql)
        check(sql)
        for op in ("~<~","~<=~","~>~","~>=~"):
            check(f"SELECT id,name {op} 'abc',short {op} 'abc' FROM names ORDER BY id")
            check(f"SELECT id FROM names WHERE 'abc' {op} name ORDER BY id")
        check("SELECT id FROM names WHERE name ~<~ 100","42883")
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
            print(layout, len(actual), 'text comparison LIKE observations matched PostgreSQL')
