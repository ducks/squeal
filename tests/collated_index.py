"""Check C-collated integer cast keys."""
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
            check("CREATE TABLE casts(k int)")
            check("INSERT INTO casts VALUES (2),(-123),(NULL),(NULL)")
            check('CREATE UNIQUE INDEX cast_key ON casts ((k::text COLLATE "C"))')
        check("SELECT pg_get_indexdef('cast_key'::regclass)")
        check("SELECT pg_get_indexdef('cast_key'::regclass, 1, true)")
        check("SELECT indcollation,indclass FROM pg_index WHERE indexrelid='cast_key'::regclass")
        check("SELECT attname,atttypid FROM pg_attribute WHERE attrelid='cast_key'::regclass AND attnum>0")
        check("INSERT INTO casts VALUES (NULL)")
        check("INSERT INTO casts VALUES (-123)","23505")
        check("SELECT count(*) FROM casts")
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
            print(layout, len(actual), 'collated index observations matched PostgreSQL')
