"""Check default expression errors."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        for expr in ["id", "t.id", "avg(id)", "sum(missing)", "avg(1)", "count(*)",
                     "(select 1)", "generate_series(1,2)", "1 + id", "coalesce(id,0)"]:
            sql = f"CREATE TABLE t(id int DEFAULT ({expr}))"
            events = query(client, sql)
            assert error_code(events), (sql, events)
            details = [(e["fields"]["C"],e["fields"]["M"],e["fields"].get("P"))
                       for e in events if e["tag"] == "E"]
            results.append((sql, details))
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
            print(layout, len(actual), 'default errors observations matched PostgreSQL')
