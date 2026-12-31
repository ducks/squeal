"""Compare pg_class relation estimates for small tables and indexes."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((sql, code))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        check('CREATE TABLE sample(i int) WITH (autovacuum_enabled=false)')
        stats = ("SELECT relname,relpages,reltuples,relallvisible,relallfrozen FROM pg_class "
                 "WHERE relname IN ('sample','by_i','by_rows','parent_stats') ORDER BY relname")
        check(stats)
        check("CREATE INDEX by_i ON sample(i)")
        check(stats)
        check("INSERT INTO sample VALUES (1),(2),(3)")
        check("CREATE INDEX by_rows ON sample(i)")
        check(stats)
        check("DROP INDEX by_rows")
        check("TRUNCATE sample")
        check(stats)
        check("CREATE TABLE parent_stats(i int) PARTITION BY RANGE(i)")
        check("CREATE TABLE child_stats PARTITION OF parent_stats FOR VALUES FROM (0) TO (10)")
        check("ANALYZE parent_stats")
        check("SELECT relpages FROM pg_class WHERE relname='parent_stats'")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-estimates-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'estimate observations matched PostgreSQL')
