"""Check C-collated partial text predicates."""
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
            results.append((sql, rows(events)))

        if not restart:
            check("CREATE TABLE hits(k int, b bool)")
            check('CREATE UNIQUE INDEX by_text ON hits(k) WHERE k::text > 50::text COLLATE "C"')
            check("""CREATE UNIQUE INDEX by_flag ON hits(k) WHERE 'a' < b::text COLLATE "C" """)
            check("INSERT INTO hits VALUES (6,NULL),(11,NULL),(11,NULL),(3,false),(4,true)")
            check("SELECT pg_get_indexdef('by_flag'::regclass)")
            check("ALTER TABLE hits ALTER b TYPE text")
        check("SELECT k,b FROM hits ORDER BY k,b")
        check("SELECT pg_get_indexdef('by_text'::regclass)")
        check("SELECT pg_get_indexdef('by_flag'::regclass)")
        check("INSERT INTO hits VALUES (6,NULL)","23505")
        check("INSERT INTO hits VALUES (3,'true')","23505")
        check("INSERT INTO hits VALUES (11,NULL)")
        check("SELECT count(*) FROM hits")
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
            print(layout, len(actual), 'Boolean rewrite observations matched PostgreSQL')
