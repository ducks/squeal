"""Check index expression types."""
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
            check('CREATE TABLE positions(a int,"CTID" int)')
            for key in ["ctid","tableoid","xmin","xmax","cmin","cmax"]:
                check(f"CREATE INDEX point_key ON positions ({key})", "0A000" if key in ["ctid","tableoid"] else "42704")
            check("CREATE INDEX point_key ON positions ((ctid >= '(7,3)'))", "0A000")
            check("CREATE INDEX point_key ON positions(a) WHERE ctid >= '(7,3)'", "0A000")
            check('CREATE INDEX point_key ON positions ("CTID")')
            check("CREATE TABLE words(a text,b text)")
            check("INSERT INTO words VALUES ('a','bc'),('ab','c'),(NULL,'d')")
            check("CREATE INDEX combined ON words ((a || b),(row(a,b)))", "42P16")
            check("CREATE INDEX combined ON words ((a || b))")
            check("UPDATE words SET a='x' WHERE a='a'")
        check("SELECT pg_get_indexdef('combined'::regclass)")
        check("SELECT pg_get_indexdef('combined'::regclass,1,true)")
        check("SELECT a || b FROM words ORDER BY 1")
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
            print(layout, len(actual), 'expression type observations matched PostgreSQL')
