"""Compare field statistics."""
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
            check("CREATE TABLE measurement(reading numeric)")
            check("CREATE TABLE sample(item measurement)")
            check("CREATE STATISTICS reading_present ON ((item).reading IS NOT NULL) FROM sample")
            check("CREATE STATISTICS reading_missing ON ((item).reading IS NULL) FROM sample")
            check("INSERT INTO sample VALUES ('(12.5)'), ('()'), (NULL)")
            check("ANALYZE sample")
        check("SELECT stxname,stxkeys,stxkind,pg_get_statisticsobjdef_columns(oid),stxexprs IS NOT NULL FROM pg_statistic_ext WHERE stxrelid='sample'::regclass ORDER BY stxname")
        check("ALTER TABLE measurement ALTER COLUMN reading TYPE bigint", "0A000")
        if restart:
            check("DROP STATISTICS reading_present")
            check("DROP TABLE sample, measurement")
            check("SELECT stxname FROM pg_statistic_ext WHERE stxname='reading_missing'")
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
            print(layout, len(actual), 'field_statistics observations matched PostgreSQL')
