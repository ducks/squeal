"""Check varchar check."""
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
            check("CREATE FOREIGN DATA WRAPPER dummy")
            check("CREATE SERVER srv FOREIGN DATA WRAPPER dummy")
            check("CREATE TABLE data(a text,b varchar)")
            check("ALTER TABLE data ADD CONSTRAINT check_b CHECK (b = 'text')")
            check("ALTER TABLE data ADD CONSTRAINT check_a CHECK (a = 'other')")
            check("CREATE FOREIGN TABLE copied(LIKE data INCLUDING CONSTRAINTS) SERVER srv")
        for table in ["data","copied"]:
            check(f"SELECT conname,pg_get_constraintdef(oid,true),pg_get_constraintdef(oid,false) FROM pg_constraint WHERE conrelid='{table}'::regclass ORDER BY conname")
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
            print(layout, len(actual), 'varchar check observations matched PostgreSQL')
