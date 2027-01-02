"""Compare changes to composite type descriptors."""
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
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TYPE packet AS (a int)")
            check("CREATE TABLE packets (item packet)")
            check("ALTER TYPE packet ALTER ATTRIBUTE a TYPE text", "0A000")
            check("DROP TABLE packets")
            check("DECLARE c SCROLL CURSOR WITH HOLD FOR SELECT ROW(11)::packet")
            check("ALTER TYPE packet ADD ATTRIBUTE b int")
            check("ALTER TYPE packet ALTER ATTRIBUTE b TYPE text")
            check("FETCH FIRST FROM c")
            check("BEGIN")
            check("ALTER TYPE packet ALTER ATTRIBUTE a TYPE int")
            check("FETCH FIRST FROM c", "22P07")
            check("ROLLBACK")
            check("FETCH FIRST FROM c")
            check("ALTER TYPE packet ALTER ATTRIBUTE a TYPE int")
            check("FETCH FIRST FROM c", "22P07")
            check("CLOSE c")
        check("SELECT ROW(7,'hello')::packet")
        if restart:
            check("DECLARE c SCROLL CURSOR WITH HOLD FOR SELECT ROW(12,'old')::packet")
            check("FETCH FIRST FROM c")
            check("ALTER TYPE packet ALTER ATTRIBUTE b SET DATA TYPE int")
            check("FETCH FIRST FROM c", "22P07")
            check("CLOSE c")
            check("DROP TYPE packet")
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
            print(layout, len(actual), 'composite change observations matched PostgreSQL')
