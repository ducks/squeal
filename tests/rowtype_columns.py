"""Compare rowtype columns."""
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
            check("CREATE TABLE measure (k int, reading numeric)")
            check("CREATE TABLE sample (m measure)")
            check("INSERT INTO sample VALUES (ROW(4,8.5)::measure), (NULL)")
        check("SELECT m, (m).reading FROM sample")
        check("ALTER TABLE measure ALTER COLUMN reading TYPE bigint", "0A000")
        check("DROP TABLE measure", "2BP01")
        if restart:
            check("DROP TABLE sample, measure")
            check("CREATE TABLE region (a int, b text) PARTITION BY LIST (a)")
            check("CREATE TABLE account (y region)")
            check("ALTER TABLE region ALTER COLUMN b TYPE varchar", "0A000")
            check("DROP TABLE region, account")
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
            print(layout, len(actual), 'rowtype_columns observations matched PostgreSQL')
