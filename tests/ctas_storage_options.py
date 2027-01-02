"""Check CREATE TABLE AS storage settings."""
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
            check('CREATE TABLE bad WITH ("Fillfactor"=10) AS SELECT 1 a', '22023')
            check("CREATE TABLE bad WITH (oids) AS SELECT 1 a", '0A000')
            check("CREATE TABLE copies(a) WITH (fillfactor=72) AS SELECT generate_series(1,10)")
            check("CREATE TABLE blanks WITH (fillfactor=80) AS SELECT * FROM copies WITH NO DATA")
        check("SELECT relname,reloptions FROM pg_class WHERE relname IN ('copies','blanks','bad') ORDER BY relname")
        check("SELECT count(*) FROM copies")
        check("SELECT count(*) FROM blanks")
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
            print(layout, len(actual), 'CTAS storage observations matched PostgreSQL')
