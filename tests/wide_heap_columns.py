"""Check wide ordinary heaps."""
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
            fields = ",".join(f"c{i} boolean" for i in range(1598))
            check(f"CREATE TABLE broad (firstc text,{fields},lastc text)")
            check(f"CREATE TABLE too_broad(firstc text,{fields},lastc text,bad int)", "54011")
            check("INSERT INTO broad(firstc,c1024,lastc) VALUES ('head',true,'tail')")
        check("SELECT firstc,c0,c1024,c1597,lastc FROM broad")
        check("SELECT * FROM broad")
        check("SELECT attnum,attname FROM pg_attribute WHERE attrelid='broad'::regclass AND attnum>1597 ORDER BY attnum")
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
            print(layout, len(actual), 'wide heap observations matched PostgreSQL')
