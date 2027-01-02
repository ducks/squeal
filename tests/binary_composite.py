"""Compare stored binary composite fields."""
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
            check("CREATE TYPE packet AS (id int, payload bytea)")
            check("CREATE TABLE packets (k int, p packet)")
            check(r"INSERT INTO packets VALUES (1,ROW(42,'\x000aff5c')::packet), (2,ROW(43,NULL)::packet), (3,ROW(NULL,'\x')::packet)")
            check(r"SELECT ROW(7,'\x4649584d45')::packet")
        check("SELECT k,p FROM packets ORDER BY k")
        check("SELECT (p).id, (p).payload FROM packets ORDER BY k")
        if restart:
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
            print(layout, len(actual), 'binary composite observations matched PostgreSQL')
