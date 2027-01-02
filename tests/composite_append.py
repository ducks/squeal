"""Compare adding attributes to stored composite values."""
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
            check("CREATE TYPE packet AS (id int)")
            check("CREATE TABLE packets (k int, p packet)")
            check("INSERT INTO packets VALUES (1,ROW(42)::packet),(2,NULL)")
            check("BEGIN")
            check("ALTER TYPE packet ADD ATTRIBUTE payload text")
            check("SELECT k,p,(p).payload FROM packets ORDER BY k")
            check("ROLLBACK")
            check("SELECT k,p FROM packets ORDER BY k")
            check("ALTER TYPE packet ADD ATTRIBUTE payload text")
            check("ALTER TYPE packet ADD ATTRIBUTE payload int", "42701")
            check("INSERT INTO packets VALUES (3,ROW(43,'example')::packet)")
            check("ALTER TYPE packet ADD ATTRIBUTE quantity bigint")
            check("INSERT INTO packets VALUES (4,ROW(44,'body',5)::packet)")
        check("SELECT k,p FROM packets ORDER BY k")
        check("SELECT (p).id, (p).payload, (p).quantity FROM packets ORDER BY k")
        if restart:
            check("CREATE TABLE typed OF packet")
            check("ALTER TYPE packet ADD ATTRIBUTE suffix int", "2BP01")
            check("DROP TABLE typed")
            check("DROP TABLE packets")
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
            print(layout, len(actual), 'composite append observations matched PostgreSQL')
