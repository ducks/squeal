"""Check unique expression statistics."""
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
            check("CREATE TABLE samples(k int)")
            check("INSERT INTO samples VALUES (1),(3),(5),(NULL)")
            check('CREATE UNIQUE INDEX sample_text ON samples ((k::text COLLATE "C"))')
            check('CREATE UNIQUE INDEX sample_div ON samples ((120/k)) WHERE k > 1')
            check('CREATE UNIQUE INDEX sample_empty ON samples ((5/k)) WHERE k < 0')
            check('CREATE UNIQUE INDEX sample_raw ON samples(k)')
            check("ALTER INDEX sample_text ALTER COLUMN 1 SET STATISTICS 100")
            check("ANALYZE samples")
        stats = ("SELECT starelid::regclass, count(*) FROM pg_statistic WHERE starelid IN ("
                 "'sample_text'::regclass, 'sample_div'::regclass, "
                 "'sample_empty'::regclass, 'sample_raw'::regclass) "
                 "GROUP BY starelid ORDER BY starelid::regclass::text")
        check(stats)
        check("SELECT stanullfrac,stawidth,stadistinct FROM pg_statistic WHERE starelid='sample_text'::regclass")
        check("SELECT stanullfrac,stawidth,stadistinct FROM pg_statistic WHERE starelid='sample_div'::regclass")
        check("REINDEX TABLE CONCURRENTLY samples")
        check(stats)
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
            print(layout, len(actual), 'unique expression statistics observations matched PostgreSQL')
