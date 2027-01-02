"""Compare composite checks."""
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
            check("CREATE TABLE measure (reading numeric)")
            check("CREATE TABLE sample (m measure CHECK ((m).reading IS NOT NULL))")
            check("INSERT INTO sample VALUES (ROW(20.1)::measure)")
        check("INSERT INTO sample VALUES (ROW(NULL)::measure)", "23514")
        check("UPDATE sample SET m=NULL", "23514")
        check("ALTER TABLE measure ALTER COLUMN reading TYPE bigint", "0A000")
        check("TABLE sample")
        if restart:
            check("ALTER TABLE sample DROP CONSTRAINT sample_m_check")
            check("INSERT INTO sample VALUES (ROW(NULL)::measure)")
            check("DROP TABLE sample, measure")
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
            print(layout, len(actual), 'composite_checks observations matched PostgreSQL')
